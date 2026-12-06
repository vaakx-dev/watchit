use std::collections::VecDeque;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStderr};
use tokio::sync::oneshot;

use watchit_core::Background;

use super::fragments::{segment_index, segment_name};
use crate::ffmpeg::Tools;

const TAIL_LINES: usize = 30;

pub enum RunEvent {
    Segment(usize, PathBuf),
    Exit(RunExit),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunExit {
    Finished,
    Stopped,
    Failed(String),
}

pub fn spawn(
    tools: &Tools,
    background: &Background,
    directory: &Path,
    args: &[String],
    stop: oneshot::Receiver<()>,
    on_event: impl Fn(RunEvent) + Send + Sync + 'static,
) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    tracing::debug!(args = %args.join(" "), "ffmpeg");
    let mut child = tools
        .ffmpeg()
        .args(args)
        .current_dir(directory)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let stderr = child.stderr.take().expect("stderr is piped");
    let directory = directory.to_path_buf();
    let shutting_down = background.stopping();
    background.spawn(async move {
        let reading = read_stderr(stderr, directory, &on_event);
        let exit = supervise(child, stop, shutting_down, reading).await;
        if let RunExit::Failed(error) = &exit {
            tracing::warn!(%error, "ffmpeg run failed");
        }
        on_event(RunEvent::Exit(exit));
    });
    Ok(())
}

async fn supervise(
    mut child: Child,
    mut stop: oneshot::Receiver<()>,
    shutting_down: impl Future<Output = ()>,
    reading: impl Future<Output = String>,
) -> RunExit {
    tokio::pin!(shutting_down);
    tokio::pin!(reading);
    let mut tail = None;
    let exited: std::io::Result<ExitStatus> = loop {
        tokio::select! {
            status = child.wait() => break status,
            output = &mut reading, if tail.is_none() => {
                tail = Some(output);
            }
            _ = &mut stop => {
                terminate(&mut child).await;
                return RunExit::Stopped;
            }
            _ = &mut shutting_down => {
                terminate(&mut child).await;
                return RunExit::Stopped;
            }
        }
    };
    let tail = match tail {
        Some(output) => output,
        None => reading.await,
    };
    match exited {
        Ok(status) if status.success() => RunExit::Finished,
        Ok(status) => RunExit::Failed(format!("ffmpeg exited with {status}: {tail}")),
        Err(error) => RunExit::Failed(error.to_string()),
    }
}

async fn terminate(child: &mut Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}

async fn read_stderr(stderr: ChildStderr, directory: PathBuf, on_event: &impl Fn(RunEvent)) -> String {
    let mut reader = BufReader::new(stderr);
    let mut tail = VecDeque::with_capacity(TAIL_LINES);
    let mut buffer = Vec::new();
    while reader.read_until(b'\n', &mut buffer).await.is_ok_and(|read| read > 0) {
        let line = String::from_utf8_lossy(&buffer).trim_end().to_owned();
        buffer.clear();
        if let Some(index) = ended_segment(&line) {
            on_event(RunEvent::Segment(index, directory.join(segment_name(index))));
        }
        if tail.len() == TAIL_LINES {
            tail.pop_front();
        }
        tail.push_back(line);
    }
    Vec::from(tail).join("\n")
}

fn ended_segment(line: &str) -> Option<usize> {
    let rest = line.split_once("segment:'")?.1;
    let (name, after) = rest.split_once('\'')?;
    if !after.ends_with(" ended") {
        return None;
    }
    segment_index(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ended_segment_parses_valid_ffmpeg_lines_only() {
        assert_eq!(ended_segment("[segment @ 0x1] segment:'0.mp4' count:0 ended"), Some(0));
        assert_eq!(ended_segment("segment:'42.mp4' ended"), Some(42));
        assert_eq!(ended_segment("segment:'42.mp4' started"), None);
        assert_eq!(ended_segment("segment:'init.mp4' ended"), None);
        assert_eq!(ended_segment("segment:'-1.mp4' ended"), None);
        assert_eq!(ended_segment("unrelated log line"), None);
    }
}
