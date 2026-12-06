use std::path::{Path, PathBuf};

use tokio::process::Command;

pub const SOURCE_FFMPEG_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/resources/ffmpeg");

#[derive(Clone, Debug)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    pub fn in_dir(dir: &Path) -> Self {
        let (ffmpeg_name, ffprobe_name) = if cfg!(windows) {
            ("ffmpeg.exe", "ffprobe.exe")
        } else {
            ("ffmpeg", "ffprobe")
        };
        Self {
            ffmpeg: dir.join(ffmpeg_name),
            ffprobe: dir.join(ffprobe_name),
        }
    }

    pub fn available(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            false
        }
        #[cfg(not(target_os = "android"))]
        {
            self.ffmpeg.is_file() && self.ffprobe.is_file()
        }
    }

    pub fn ffmpeg(&self) -> Command {
        quiet(&self.ffmpeg)
    }

    pub fn ffprobe(&self) -> Command {
        quiet(&self.ffprobe)
    }
}

fn quiet(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.kill_on_drop(true).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command
}
