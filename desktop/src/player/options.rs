use std::env;
use std::path::PathBuf;

use libmpv2::Mpv;

use crate::logging;

const OPTIONS: &[(&str, &str)] = &[
    ("gpu-context", "d3d11"),
    ("d3d11-output-format", "auto"),
    ("d3d11-output-csp", "auto"),
    ("target-colorspace-hint", "auto"),
    ("target-colorspace-hint-mode", "target"),
    ("tone-mapping", "bt.2390"),
    ("dither-depth", "auto"),
    ("deband", "yes"),
    ("scale", "spline36"),
    ("cscale", "spline36"),
    ("keep-open", "yes"),
    ("stop-screensaver", "yes"),
    ("volume-max", "200"),
    ("input-default-bindings", "no"),
    ("input-vo-keyboard", "no"),
    ("osc", "no"),
    ("cache", "yes"),
    ("cache-pause-initial", "no"),
    ("demuxer-readahead-secs", "20"),
    ("demuxer-lavf-probesize", "2000000"),
    ("demuxer-lavf-analyzeduration", "2"),
    ("network-timeout", "15"),
    ("stream-lavf-o", "reconnect=1,reconnect_streamed=1,reconnect_delay_max=2"),
];

pub fn screenshot_directory() -> PathBuf {
    let base = env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    base.join("Pictures").join("Watchit")
}

pub fn create(wid: isize) -> Result<Mpv, String> {
    let screenshots = screenshot_directory().to_string_lossy().into_owned();
    Mpv::with_initializer(|init| {
        init.set_property("wid", wid as i64)?;
        init.set_property("title", "Watchit")?;
        init.set_property("audio-client-name", "Watchit")?;
        init.set_property("msg-level", "all=warn,cplayer=info,vo=info")?;
        init.set_property("hwdec", "auto")?;
        init.set_property("vo", "gpu-next,gpu,")?;
        init.set_property("screenshot-directory", screenshots.as_str())?;
        for (name, value) in OPTIONS {
            if let Err(error) = init.set_property(name, *value) {
                logging::log("mpv", format!("cannot set {name}={value}: {error:?}"));
            }
        }
        Ok(())
    })
    .map_err(|error| format!("cannot build mpv: {error:?}"))
}
