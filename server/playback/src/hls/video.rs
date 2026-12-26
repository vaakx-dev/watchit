use crate::decide::VideoTarget;
use crate::probe::{Transfer, VideoStream};

const TONEMAP_CUDA: &str = "tonemap_cuda=format=yuv420p:p=bt709:t=bt709:m=bt709:tonemap=bt2390:peak=100:desat=0";
const TONEMAP_CPU: &str = "format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p";
pub const HEVC_TAG: &str = "hvc1";
const H264_BITRATE_1080P: f64 = 10_000_000.0;
const MIN_BITRATE: f64 = 2_000_000.0;
const MAX_BITRATE: f64 = 30_000_000.0;

#[derive(Clone, Debug)]
pub struct Encode {
    pub stream: u32,
    pub target: VideoTarget,
    pub nvenc: bool,
    pub gpu_filter: bool,
    pub gpu_decode: bool,
    pub ten_bit: bool,
    pub source_transfer: Transfer,
    pub gop: u32,
    pub burn_in: Option<u32>,
}

impl Encode {
    pub fn new(video: &VideoStream, target: VideoTarget, nvenc: bool, tonemap_cuda: bool, gop: u32, burn_in: Option<u32>) -> Self {
        let source_transfer = if video.dolby_vision.is_some() { Transfer::Pq } else { video.transfer };
        let gpu_filter = nvenc && (!target.tonemap || tonemap_cuda);
        Self {
            stream: video.index,
            target,
            nvenc,
            gpu_filter,
            gpu_decode: gpu_filter && nvdec_decodes(video),
            ten_bit: video.bit_depth > 8,
            source_transfer,
            gop,
            burn_in,
        }
    }

    pub fn input_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if self.gpu_filter {
            args.extend(strings(&["-init_hw_device", "cuda=cu:0", "-filter_hw_device", "cu"]));
        }
        if self.gpu_decode {
            args.extend(strings(&[
                "-hwaccel",
                "cuda",
                "-hwaccel_output_format",
                "cuda",
                "-hwaccel_flags",
                "+unsafe_output",
                "-threads",
                "1",
            ]));
        }
        args
    }

    pub fn output_args(&self) -> Vec<String> {
        let graph = if self.gpu_filter { self.gpu_graph() } else { self.cpu_graph() };
        let mut args = strings(&["-filter_complex", &graph, "-map", "[v]"]);
        args.extend(self.codec_args());
        args
    }

    pub fn software_fallback(&self) -> Option<Self> {
        if !self.nvenc && !self.gpu_filter && !self.gpu_decode {
            return None;
        }
        let mut fallback = self.clone();
        fallback.nvenc = false;
        fallback.gpu_filter = false;
        fallback.gpu_decode = false;
        if fallback.target.keep_hdr.take().is_some() {
            fallback.target.tonemap = true;
        }
        Some(fallback)
    }

    fn gpu_graph(&self) -> String {
        let VideoTarget {
            width,
            height,
            keep_hdr,
            tonemap,
        } = self.target;
        let mut graph = format!("[0:{}]", self.stream);
        if !self.gpu_decode {
            graph += &format!("format={},hwupload,", if self.ten_bit { "p010le" } else { "nv12" });
        }
        if tonemap {
            graph += &format!(
                "setparams=color_primaries=bt2020:color_trc={}:colorspace=bt2020nc,scale_cuda=w={width}:h={height},{TONEMAP_CUDA}",
                trc(self.source_transfer)
            );
        } else {
            let format = if keep_hdr.is_some() { "p010le" } else { "yuv420p" };
            graph += &format!("scale_cuda=w={width}:h={height}:format={format}");
        }
        if let Some(subtitle) = self.burn_in {
            graph += &format!(
                "[main];[0:{subtitle}]scale={width}:{height}:force_original_aspect_ratio=decrease,format=yuva420p,hwupload[sub];[main][sub]overlay_cuda=x=(main_w-overlay_w)/2:y=(main_h-overlay_h)/2:eof_action=pass:repeatlast=0"
            );
        }
        graph + "[v]"
    }

    fn cpu_graph(&self) -> String {
        let VideoTarget { width, height, tonemap, .. } = self.target;
        let mut graph = format!("[0:{}]", self.stream);
        if tonemap {
            graph += &format!("zscale=w={width}:h={height}:t=linear:npl=100,{TONEMAP_CPU}");
        } else {
            graph += &format!("scale={width}:{height},format=yuv420p");
        }
        if let Some(subtitle) = self.burn_in {
            graph += &format!(
                "[main];[0:{subtitle}]scale={width}:{height}:force_original_aspect_ratio=decrease[sub];[main][sub]overlay=x=(W-w)/2:y=(H-h)/2:eof_action=pass:repeatlast=0,format=yuv420p"
            );
        }
        graph + "[v]"
    }

    fn codec_args(&self) -> Vec<String> {
        let h264_bitrate = h264_bitrate(self.target.width, self.target.height);
        let gop = self.gop.to_string();
        let gop_args = ["-g:v:0", &gop, "-keyint_min:v:0", &gop];
        let mut args = match (self.nvenc, self.target.keep_hdr) {
            (true, Some(transfer)) => {
                let mut args = strings(&[
                    "-c:v",
                    "hevc_nvenc",
                    "-preset",
                    "p4",
                    "-profile:v",
                    "main10",
                    "-tag:v",
                    HEVC_TAG,
                    "-spatial-aq",
                    "1",
                    "-aq-strength",
                    "15",
                ]);
                args.extend(bitrate_args(h264_bitrate * 2 / 3));
                args.extend(strings(&[
                    "-color_primaries",
                    "bt2020",
                    "-color_trc",
                    trc(transfer),
                    "-colorspace",
                    "bt2020nc",
                ]));
                args
            }
            (true, None) => {
                let mut args = strings(&["-c:v", "h264_nvenc", "-preset", "p4", "-profile:v", "high"]);
                args.extend(bitrate_args(h264_bitrate));
                args
            }
            (false, _) => {
                let mut args = strings(&[
                    "-c:v",
                    "libx264",
                    "-preset",
                    "veryfast",
                    "-crf",
                    "23",
                    "-profile:v",
                    "high",
                    "-sc_threshold:v:0",
                    "0",
                ]);
                args.extend(strings(&[
                    "-maxrate",
                    &h264_bitrate.to_string(),
                    "-bufsize",
                    &(h264_bitrate * 2).to_string(),
                ]));
                args
            }
        };
        args.extend(strings(&gop_args));
        args
    }
}

fn nvdec_decodes(video: &VideoStream) -> bool {
    let eight_bit = matches!(video.pixel_format.as_str(), "yuv420p" | "yuvj420p" | "nv12");
    let ten_bit = matches!(video.pixel_format.as_str(), "yuv420p10le" | "p010le");
    match video.codec.as_str() {
        "hevc" | "av1" | "vp9" => eight_bit || ten_bit,
        "h264" | "mpeg2video" | "vc1" | "vp8" | "mpeg4" => eight_bit,
        _ => false,
    }
}

fn trc(transfer: Transfer) -> &'static str {
    match transfer {
        Transfer::Hlg => "arib-std-b67",
        Transfer::Pq | Transfer::Sdr => "smpte2084",
    }
}

fn h264_bitrate(width: u32, height: u32) -> u64 {
    let pixels = f64::from(width) * f64::from(height);
    (H264_BITRATE_1080P * pixels / (1920.0 * 1080.0)).clamp(MIN_BITRATE, MAX_BITRATE) as u64
}

fn bitrate_args(bitrate: u64) -> Vec<String> {
    strings(&[
        "-b:v",
        &bitrate.to_string(),
        "-maxrate",
        &bitrate.to_string(),
        "-bufsize",
        &(bitrate * 2).to_string(),
    ])
}

pub fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(codec: &str, pixel_format: &str, bit_depth: u32, transfer: Transfer) -> VideoStream {
        VideoStream {
            index: 0,
            codec: codec.into(),
            pixel_format: pixel_format.into(),
            bit_depth,
            width: 3840,
            height: 2160,
            frame_rate: Some(24.0),
            transfer,
            dolby_vision: None,
        }
    }

    #[test]
    fn software_fallback_downgrades_nvenc_hdr_to_cpu_tonemap_h264() {
        let stream = video("hevc", "yuv420p10le", 10, Transfer::Pq);
        let target = VideoTarget {
            width: 1920,
            height: 1080,
            keep_hdr: Some(Transfer::Pq),
            tonemap: false,
        };
        let gpu = Encode::new(&stream, target, true, true, 144, None);
        assert!(gpu.nvenc && gpu.gpu_decode);
        assert!(gpu.output_args().iter().any(|arg| arg == "hevc_nvenc"));

        let cpu = gpu.software_fallback().expect("hardware encode has fallback");
        assert!(!cpu.nvenc && !cpu.gpu_decode);
        assert!(cpu.target.keep_hdr.is_none());
        assert!(cpu.target.tonemap);
        assert!(cpu.input_args().is_empty());
        assert!(cpu.output_args().iter().any(|arg| arg == "libx264"));
        assert!(cpu.software_fallback().is_none());
    }

    #[test]
    fn software_fallback_downgrades_nvenc_sdr_without_enabling_tonemap() {
        let stream = video("h264", "yuv420p", 8, Transfer::Sdr);
        let target = VideoTarget {
            width: 1280,
            height: 720,
            keep_hdr: None,
            tonemap: false,
        };
        let gpu = Encode::new(&stream, target, true, true, 144, None);
        let cpu = gpu.software_fallback().expect("hardware encode has fallback");
        assert!(!cpu.nvenc && !cpu.gpu_decode);
        assert!(!cpu.target.tonemap);
        assert!(cpu.output_args().iter().any(|arg| arg == "libx264"));
    }

    #[test]
    fn hdr_tonemap_uses_cpu_filter_when_tonemap_cuda_is_unavailable() {
        let stream = video("hevc", "yuv420p10le", 10, Transfer::Pq);
        let target = VideoTarget {
            width: 1920,
            height: 1080,
            keep_hdr: None,
            tonemap: true,
        };
        let encode = Encode::new(&stream, target, true, false, 144, None);
        assert!(encode.nvenc);
        assert!(!encode.gpu_filter);
        assert!(!encode.gpu_decode);
        assert!(encode.input_args().is_empty());
        let args = encode.output_args();
        assert!(args.iter().any(|arg| arg.contains("tonemap=hable")));
        assert!(!args.iter().any(|arg| arg.contains("tonemap_cuda")));
        assert!(args.iter().any(|arg| arg == "h264_nvenc"));
        assert!(encode.software_fallback().is_some());
    }
}
