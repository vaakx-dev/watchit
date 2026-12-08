use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::Value;

fn extract_handler_commands(main_rs: &str) -> BTreeSet<String> {
    let start = main_rs.find("tauri::generate_handler![").expect("missing generate_handler");
    let body = &main_rs[start..];
    let open = body.find('[').unwrap() + 1;
    let close = body[open..].find(']').unwrap();
    body[open..open + close]
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| entry.rsplit("::").next().unwrap().to_string())
        .collect()
}

fn extract_manifest_commands(build_rs: &str) -> BTreeSet<String> {
    let start = build_rs.find(".commands(&[").expect("missing AppManifest commands");
    let body = &build_rs[start..];
    let open = body.find('[').unwrap() + 1;
    let close = body[open..].find(']').unwrap();
    body[open..open + close]
        .split(',')
        .map(str::trim)
        .filter_map(|entry| entry.strip_prefix('"')?.strip_suffix('"'))
        .map(String::from)
        .collect()
}

fn extract_capability_permissions(json_str: &str) -> BTreeSet<String> {
    let parsed: Value = serde_json::from_str(json_str).expect("invalid capabilities json");
    parsed["permissions"]
        .as_array()
        .expect("missing permissions array")
        .iter()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}

#[test]
fn every_tauri_command_is_declared_in_build_manifest_and_capabilities() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let main_rs = fs::read_to_string(root.join("src/main.rs")).unwrap();
    let build_rs = fs::read_to_string(root.join("build.rs")).unwrap();
    let caps_json = fs::read_to_string(root.join("capabilities/default.json")).unwrap();

    let handlers = extract_handler_commands(&main_rs);
    let manifest = extract_manifest_commands(&build_rs);
    let permissions = extract_capability_permissions(&caps_json);

    assert_eq!(handlers, manifest, "main.rs handlers and build.rs AppManifest commands diverged");
    for command in &handlers {
        let permission = format!("allow-{}", command.replace('_', "-"));
        assert!(
            permissions.contains(&permission),
            "missing permission '{permission}' in desktop/capabilities/default.json for command '{command}'"
        );
    }
}

fn collect_web_invoke_commands(dir: &Path, out: &mut BTreeSet<String>) {
    let entries = fs::read_dir(dir).expect("read web/src directory");
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_web_invoke_commands(&path, out);
            continue;
        }
        let Some(ext) = path.extension().and_then(|value| value.to_str()) else {
            continue;
        };
        if ext != "ts" && ext != "tsx" {
            continue;
        }
        let name = path.file_name().and_then(|value| value.to_str()).unwrap_or("");
        if name.contains(".test.") {
            continue;
        }
        let source = fs::read_to_string(&path).expect("read web source file");
        let mut cursor = source.as_str();
        while let Some(pos) = cursor.find("invoke") {
            let prev = cursor[..pos].chars().next_back();
            let rest = &cursor[pos + "invoke".len()..];
            cursor = rest;
            if prev.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.') {
                continue;
            }
            let mut trimmed = rest.trim_start();
            if trimmed.starts_with('<') {
                let Some(close) = trimmed.find('>') else {
                    continue;
                };
                trimmed = trimmed[close + 1..].trim_start();
            }
            let Some(after_paren) = trimmed.strip_prefix('(') else {
                continue;
            };
            let arg = after_paren.trim_start();
            let quote = match arg.chars().next() {
                Some('\'') => '\'',
                Some('"') => '"',
                _ => continue,
            };
            let after_quote = &arg[1..];
            let Some(end_quote) = after_quote.find(quote) else {
                continue;
            };
            let command = &after_quote[..end_quote];
            if !command.is_empty() && command.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_') {
                out.insert(command.to_string());
            }
        }
    }
}

#[test]
fn every_web_tauri_invoke_matches_a_declared_command() {
    let desktop_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo_root = desktop_root.parent().expect("repo root");
    let desktop_build = fs::read_to_string(desktop_root.join("build.rs")).unwrap();
    let mobile_build = fs::read_to_string(repo_root.join("mobile/build.rs")).unwrap();

    let mut declared = extract_manifest_commands(&desktop_build);
    declared.extend(extract_manifest_commands(&mobile_build));

    let mut invoked = BTreeSet::new();
    collect_web_invoke_commands(&repo_root.join("web/src"), &mut invoked);
    assert!(!invoked.is_empty(), "expected at least one Tauri invoke in web/src");

    let undeclared: Vec<String> = invoked
        .into_iter()
        .filter(|command| !declared.contains(command))
        .collect();
    assert!(
        undeclared.is_empty(),
        "web/src invokes undeclared Tauri commands: {undeclared:?}"
    );
}
