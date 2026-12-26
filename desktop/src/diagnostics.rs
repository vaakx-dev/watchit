use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

use crate::logging;

const MAX_LOG_TAIL_BYTES: usize = 256 * 1024;
const MAX_KEPT_REPORTS: usize = 5;
const REPORTS_SUBDIR: &str = "watchit-reports";
const SECRET_PREFIXES: &[&str] = &[
    "authorization:",
    "bearer ",
    "token=",
    "access_token=",
    "secret=",
    "password=",
    "api_key=",
];

#[tauri::command]
pub fn get_diagnostics(app: AppHandle) -> String {
    build_diagnostics(&app)
}

#[tauri::command]
pub fn export_problem_report(app: AppHandle, note: String, include_logs: bool) -> Result<String, String> {
    let dir = env::temp_dir().join(REPORTS_SUBDIR);
    export_report_to(&dir, &build_diagnostics(&app), &note, include_logs, &logging::read_recent_logs(MAX_LOG_TAIL_BYTES))
}

fn build_diagnostics(app: &AppHandle) -> String {
    let version = watchit_server::about::version();
    let git_sha = watchit_server::about::git_sha();
    let build = if watchit_server::about::embeds_revision(version, git_sha) {
        version.to_string()
    } else {
        format!("{version} ({git_sha})")
    };
    let screen = app
        .get_window("main")
        .and_then(|window| window.current_monitor().ok().flatten())
        .map(|monitor| format!("{}x{} @{:.2}x", monitor.size().width, monitor.size().height, monitor.scale_factor()))
        .unwrap_or_else(|| "unknown".to_string());
    let logs = logging::read_recent_logs(MAX_LOG_TAIL_BYTES);
    let raw = format!(
        "Watchit Desktop Diagnostics\nVersion: {build}\nOS: {} {}\nDisplay: {screen}\n\n--- Recent Logs ---\n{logs}",
        env::consts::OS,
        env::consts::ARCH
    );
    redact(&raw)
}

pub fn redact(input: &str) -> String {
    let profile = env::var("USERPROFILE").ok();
    let mut lines = Vec::new();
    for line in input.lines() {
        let mut cleaned = line.to_string();
        if let Some(home) = profile.as_deref().filter(|value| !value.is_empty()) {
            cleaned = replace_case_insensitive(&cleaned, home, "<USER_HOME>");
        }
        cleaned = redact_user_paths(&cleaned);
        cleaned = redact_secrets(&cleaned);
        lines.push(cleaned);
    }
    lines.join("\n")
}

fn replace_case_insensitive(text: &str, needle: &str, replacement: &str) -> String {
    let lower_text = text.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    if lower_needle.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while let Some(pos) = lower_text[index..].find(&lower_needle) {
        let start = index + pos;
        out.push_str(&text[index..start]);
        out.push_str(replacement);
        index = start + needle.len();
    }
    out.push_str(&text[index..]);
    out
}

fn redact_user_paths(line: &str) -> String {
    let marker = ":\\users\\";
    let lower = line.to_ascii_lowercase();
    if !lower.contains(marker) {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0;
    while let Some(pos) = lower[cursor..].find(marker) {
        let name_start = cursor + pos + marker.len();
        let rest = &line[name_start..];
        let name_len = rest.find(['\\', '/', ' ', '"', '\'']).unwrap_or(rest.len());
        out.push_str(&line[cursor..name_start]);
        if name_len > 0 {
            out.push_str("<redacted>");
        }
        cursor = name_start + name_len;
    }
    out.push_str(&line[cursor..]);
    out
}

fn redact_secrets(line: &str) -> String {
    let mut current = line.to_string();
    for prefix in SECRET_PREFIXES {
        current = redact_secret_prefix(&current, prefix);
    }
    current
}

fn redact_secret_prefix(line: &str, prefix: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if !lower.contains(prefix) {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0;
    while let Some(pos) = lower[cursor..].find(prefix) {
        let after_prefix = cursor + pos + prefix.len();
        let rest = &line[after_prefix..];
        let leading_ws = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let value_start = after_prefix + leading_ws;
        let value_rest = &line[value_start..];
        let mut trim_len = value_rest
            .find([' ', '\t', '&', '"', '\'', ';', ','])
            .unwrap_or(value_rest.len());
        if prefix == "authorization:" && trim_len < value_rest.len() {
            let after_first = &value_rest[trim_len..];
            let sep_len = after_first.len() - after_first.trim_start_matches([' ', '\t']).len();
            if sep_len > 0 {
                let second_rest = &after_first[sep_len..];
                let second_len = second_rest
                    .find([' ', '\t', '&', '"', '\'', ';', ','])
                    .unwrap_or(second_rest.len());
                if second_len > 0 && !second_rest[..second_len].contains('=') {
                    trim_len += sep_len + second_len;
                }
            }
        }
        out.push_str(&line[cursor..value_start]);
        out.push_str("<redacted>");
        cursor = value_start + trim_len;
    }
    out.push_str(&line[cursor..]);
    out
}

fn export_report_to(dir: &Path, diagnostics: &str, note: &str, include_logs: bool, raw_logs: &str) -> Result<String, String> {
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    prune_old_reports(dir, MAX_KEPT_REPORTS.saturating_sub(1));

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let zip_path = dir.join(format!("watchit-report-{stamp}.zip"));
    let mut entries: Vec<(&str, Vec<u8>)> = vec![
        ("diagnostics.txt", diagnostics.as_bytes().to_vec()),
        ("note.txt", redact(note).into_bytes()),
    ];
    if include_logs {
        entries.push(("watchit-desktop.log", redact(raw_logs).into_bytes()));
    }
    write_store_zip(&zip_path, &entries).map_err(|error| error.to_string())?;
    Ok(zip_path.to_string_lossy().into_owned())
}

fn prune_old_reports(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut zips: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("zip"))
        .map(|path| {
            let modified = fs::metadata(&path).and_then(|meta| meta.modified()).unwrap_or(UNIX_EPOCH);
            (modified, path)
        })
        .collect();
    zips.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    for (_, stale) in zips.into_iter().skip(keep) {
        let _ = fs::remove_file(stale);
    }
}

fn write_store_zip(path: &Path, files: &[(&str, Vec<u8>)]) -> std::io::Result<()> {
    let mut file = fs::File::create(path)?;
    let mut central = Vec::new();
    let mut offset: u32 = 0;

    for (name, data) in files {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let len = data.len() as u32;

        file.write_all(&0x04034b50u32.to_le_bytes())?;
        file.write_all(&20u16.to_le_bytes())?;
        file.write_all(&0u16.to_le_bytes())?;
        file.write_all(&0u16.to_le_bytes())?;
        file.write_all(&0u16.to_le_bytes())?;
        file.write_all(&0u16.to_le_bytes())?;
        file.write_all(&crc.to_le_bytes())?;
        file.write_all(&len.to_le_bytes())?;
        file.write_all(&len.to_le_bytes())?;
        file.write_all(&(name_bytes.len() as u16).to_le_bytes())?;
        file.write_all(&0u16.to_le_bytes())?;
        file.write_all(name_bytes)?;
        file.write_all(data)?;

        central.extend_from_slice(&0x02014b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        offset = offset.saturating_add(30 + name_bytes.len() as u32 + len);
    }

    let central_offset = offset;
    let central_size = central.len() as u32;
    let count = files.len() as u16;
    file.write_all(&central)?;
    file.write_all(&0x06054b50u32.to_le_bytes())?;
    file.write_all(&0u16.to_le_bytes())?;
    file.write_all(&0u16.to_le_bytes())?;
    file.write_all(&count.to_le_bytes())?;
    file.write_all(&count.to_le_bytes())?;
    file.write_all(&central_size.to_le_bytes())?;
    file.write_all(&central_offset.to_le_bytes())?;
    file.write_all(&0u16.to_le_bytes())?;
    Ok(())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::storage::TempDir;

    use super::{export_report_to, redact};

    #[test]
    fn redacts_tokens_and_windows_user_paths() {
        let sample = "GET /api?token=secret123 path=C:\\Users\\alex\\AppData\\watchit.log\nBearer abcdef987654";
        let cleaned = redact(sample);
        assert!(!cleaned.contains("secret123"));
        assert!(!cleaned.contains("abcdef987654"));
        assert!(!cleaned.contains("\\alex\\"));
        assert!(cleaned.contains("<redacted>"));
    }

    #[test]
    fn redacts_multiple_secrets_and_paths_on_same_line() {
        let sample = "Authorization: Bearer tok111 url=http://x?token=tok222&api_key=key333 src=C:\\Users\\sam\\a dst=D:\\Users\\pat\\b";
        let cleaned = redact(sample);
        assert!(!cleaned.contains("tok111"));
        assert!(!cleaned.contains("tok222"));
        assert!(!cleaned.contains("key333"));
        assert!(!cleaned.contains("\\sam\\"));
        assert!(!cleaned.contains("\\pat\\"));
    }

    #[test]
    fn redacts_authorization_basic_and_custom_schemes_with_leading_spaces() {
        let sample = "Authorization: Basic dXNlcjpwYXNz\nauthorization:   Token mysecret999 next=ok";
        let cleaned = redact(sample);
        assert!(!cleaned.contains("dXNlcjpwYXNz"));
        assert!(!cleaned.contains("Basic"));
        assert!(!cleaned.contains("mysecret999"));
        assert!(cleaned.contains("next=ok"));
    }

    #[test]
    fn exports_zip_and_prunes_stale_reports() {
        let dir = TempDir::new("diag");
        for index in 0..7 {
            fs::write(dir.0.join(format!("watchit-report-{index}.zip")), b"old").unwrap();
        }
        let zip_path = export_report_to(&dir.0, "diag", "video stalled", true, "log line").unwrap();
        let bytes = fs::read(&zip_path).unwrap();
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        let count = fs::read_dir(&dir.0).unwrap().count();
        assert!(count <= 5);
    }
}
