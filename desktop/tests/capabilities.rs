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
