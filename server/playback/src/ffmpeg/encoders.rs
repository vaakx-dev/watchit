use std::time::Duration;

use super::Tools;

const TEST_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, Default)]
pub struct Encoders {
    pub h264_nvenc: bool,
    pub hevc_nvenc: bool,
    pub tonemap_cuda: bool,
}

struct Probe {
    name: &'static str,
    encoder: &'static str,
    filter: &'static str,
    options: &'static [&'static str],
}

const H264_PROBE: Probe = Probe {
    name: "h264_nvenc",
    encoder: "h264_nvenc",
    filter: "format=nv12,hwupload,scale_cuda=format=yuv420p",
    options: &["-preset", "p4", "-profile:v", "high"],
};

const HEVC_PROBE: Probe = Probe {
    name: "hevc_nvenc",
    encoder: "hevc_nvenc",
    filter: "format=nv12,hwupload,scale_cuda=format=p010le",
    options: &["-preset", "p4", "-profile:v", "main10"],
};

const TONEMAP_CUDA_PROBE: Probe = Probe {
    name: "tonemap_cuda",
    encoder: "h264_nvenc",
    filter: "format=p010le,setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc,hwupload,scale_cuda=w=320:h=240,tonemap_cuda=format=yuv420p:p=bt709:t=bt709:m=bt709:tonemap=bt2390:peak=100:desat=0",
    options: &["-preset", "p4", "-profile:v", "high"],
};

pub async fn detect(tools: &Tools) -> Encoders {
    let (h264_nvenc, hevc_nvenc, tonemap_cuda) = tokio::join!(
        works(tools, &H264_PROBE),
        works(tools, &HEVC_PROBE),
        works(tools, &TONEMAP_CUDA_PROBE),
    );
    let mut working = Vec::new();
    if h264_nvenc {
        working.push(H264_PROBE.name);
    }
    if hevc_nvenc {
        working.push(HEVC_PROBE.name);
    }
    if tonemap_cuda {
        working.push(TONEMAP_CUDA_PROBE.name);
    }
    tracing::info!(?working, "hardware video encoders");
    Encoders {
        h264_nvenc,
        hevc_nvenc,
        tonemap_cuda,
    }
}

async fn works(tools: &Tools, probe: &Probe) -> bool {
    let mut command = tools.ffmpeg();
    command
        .args(["-hide_banner", "-v", "error", "-init_hw_device", "cuda=cu:0", "-filter_hw_device", "cu"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=24",
            "-frames:v",
            "1",
            "-vf",
            probe.filter,
            "-c:v",
            probe.encoder,
        ])
        .args(probe.options)
        .args(["-f", "null", "-"]);
    let output = match tokio::time::timeout(TEST_TIMEOUT, command.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => {
            tracing::warn!(probe = probe.name, %error, "ffmpeg could not start");
            return false;
        }
        Err(_) => {
            tracing::warn!(probe = probe.name, "encoder test timed out");
            return false;
        }
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        tracing::warn!(probe = probe.name, stderr = %stderr.trim(), "encoder test failed");
    }
    output.status.success()
}
