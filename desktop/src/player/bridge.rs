use libmpv2::Format;
use serde_json::Value;
use tauri::State;

use super::Player;
use super::events::format_of;

const OBSERVABLE_PROPS: &[&str] = &[
    "pause",
    "time-pos",
    "duration",
    "volume",
    "mute",
    "speed",
    "sub-delay",
    "track-list",
    "aid",
    "sid",
    "paused-for-cache",
    "seeking",
    "eof-reached",
    "demuxer-cache-state",
    "audio-device-list",
    "audio-device",
];

const WRITABLE_PROPS: &[&str] = &[
    "start",
    "pause",
    "time-pos",
    "volume",
    "mute",
    "aid",
    "audio-device",
    "sid",
    "speed",
    "sub-delay",
    "video-aspect-override",
    "keepaspect",
    "panscan",
    "sub-scale",
    "sub-back-color",
    "sub-pos",
];

const ALLOWED_COMMANDS: &[&str] = &["loadfile", "sub-add", "stop"];

fn validate_observe_prop(prop: &str) -> Result<(), String> {
    if OBSERVABLE_PROPS.contains(&prop) {
        Ok(())
    } else {
        Err(format!("disallowed observe property {prop}"))
    }
}

fn validate_set_prop(prop: &str) -> Result<(), String> {
    if WRITABLE_PROPS.contains(&prop) {
        Ok(())
    } else {
        Err(format!("disallowed writable property {prop}"))
    }
}

fn validate_command(command: &str, arg_count: usize) -> Result<(), String> {
    if !ALLOWED_COMMANDS.contains(&command) {
        return Err(format!("disallowed command {command}"));
    }
    match command {
        "loadfile" if arg_count != 1 => Err("loadfile expects exactly 1 argument".into()),
        "sub-add" if !(1..=4).contains(&arg_count) => Err("sub-add expects 1 to 4 arguments".into()),
        "stop" if arg_count != 0 => Err("stop expects no arguments".into()),
        _ => Ok(()),
    }
}

#[tauri::command]
pub fn mpv_message(player: State<Player>, msg: Value) -> Result<(), String> {
    player.handle(&msg)
}

impl Player {
    fn handle(&self, msg: &Value) -> Result<(), String> {
        let name = msg.get(0).and_then(Value::as_str).ok_or("missing function")?;
        let args = msg.get(1).ok_or("missing args")?;
        match name {
            "mpv-observe-prop" => self.observe_property(args),
            "mpv-set-prop" => self.set_property(args),
            "mpv-command" => self.command(args),
            other => Err(format!("unsupported message {other}")),
        }
    }

    fn observe_property(&self, args: &Value) -> Result<(), String> {
        let prop = args.as_str().ok_or("prop must be a string")?;
        validate_observe_prop(prop)?;
        let format: Format = format_of(prop);
        let active = self.ensure_started()?;
        active
            .observe
            .lock()
            .unwrap()
            .send((prop.to_string(), format))
            .map_err(|error| error.to_string())
    }

    fn set_property(&self, args: &Value) -> Result<(), String> {
        let prop = args.get(0).and_then(Value::as_str).ok_or("missing prop")?;
        validate_set_prop(prop)?;
        let value = args.get(1).ok_or("unsupported value")?;
        if !matches!(value, Value::Bool(_) | Value::Number(_) | Value::String(_)) {
            return Err("unsupported value".into());
        }
        let active = self.ensure_started()?;
        let result = match value {
            Value::Bool(value) => active.mpv.set_property(prop, *value),
            Value::Number(value) => match value.as_i64() {
                Some(whole) => active.mpv.set_property(prop, whole),
                None => active.mpv.set_property(prop, value.as_f64().unwrap_or(0.0)),
            },
            Value::String(value) => active.mpv.set_property(prop, value.as_str()),
            _ => unreachable!(),
        };
        result.map_err(|error| error.to_string())
    }

    fn command(&self, args: &Value) -> Result<(), String> {
        let parts: Vec<String> = args
            .as_array()
            .ok_or("command must be an array")?
            .iter()
            .map(|part| part.as_str().map(String::from).unwrap_or_else(|| part.to_string()))
            .collect();
        let (command, rest) = parts.split_first().ok_or("empty command")?;
        validate_command(command, rest.len())?;
        let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
        self.ensure_started()?
            .mpv
            .command(command, &rest)
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{validate_command, validate_observe_prop, validate_set_prop};

    #[test]
    fn allows_expected_mpv_bridge_operations_and_rejects_dangerous_ones() {
        assert!(validate_observe_prop("time-pos").is_ok());
        assert!(validate_observe_prop("audio-device-list").is_ok());
        assert!(validate_observe_prop("log-file").is_err());

        assert!(validate_set_prop("pause").is_ok());
        assert!(validate_set_prop("sub-scale").is_ok());
        assert!(validate_set_prop("log-file").is_err());
        assert!(validate_set_prop("screenshot-directory").is_err());
        assert!(validate_set_prop("script").is_err());

        assert!(validate_command("loadfile", 1).is_ok());
        assert!(validate_command("loadfile", 3).is_err());
        assert!(validate_command("sub-add", 4).is_ok());
        assert!(validate_command("sub-add", 0).is_err());
        assert!(validate_command("stop", 0).is_ok());
        assert!(validate_command("stop", 1).is_err());
        assert!(validate_command("run", 1).is_err());
        assert!(validate_command("subprocess", 1).is_err());
    }
}
