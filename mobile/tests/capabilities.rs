use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde::Deserialize;

#[derive(Deserialize)]
struct RemoteConfig {
    urls: Vec<String>,
}

#[derive(Deserialize)]
struct CapabilityFile {
    remote: RemoteConfig,
    permissions: Vec<String>,
}

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn load_default_capability() -> CapabilityFile {
    let raw = fs::read_to_string(manifest_dir().join("capabilities/default.json"))
        .expect("read capabilities/default.json");
    serde_json::from_str(&raw).expect("parse capabilities/default.json")
}

fn extract_build_rs_commands() -> Vec<String> {
    let raw = fs::read_to_string(manifest_dir().join("build.rs")).expect("read build.rs");
    let start = raw
        .find(".commands(&[")
        .expect("find commands list in build.rs");
    let after = &raw[start..];
    let end = after.find("])").expect("find end of commands list");
    let slice = &after[..end];
    slice
        .split('"')
        .skip(1)
        .step_by(2)
        .map(ToOwned::to_owned)
        .collect()
}

fn allow_permission_for(command: &str) -> String {
    format!("allow-{}", command.replace('_', "-"))
}

#[test]
fn remote_capability_matches_ephemeral_localhost_and_explicit_ports() {
    let capability = load_default_capability();
    let urls: BTreeSet<&str> = capability.remote.urls.iter().map(String::as_str).collect();
    assert!(urls.contains("http://127.0.0.1:*/*"));
    assert!(urls.contains("http://*:*/*"));
    assert!(urls.contains("https://*:*/*"));
    assert!(urls.contains("http://*/*"));
    assert!(urls.contains("https://*/*"));
}

#[test]
fn every_build_rs_command_is_allowed_in_default_capability() {
    let capability = load_default_capability();
    let permissions: BTreeSet<&str> = capability.permissions.iter().map(String::as_str).collect();
    let commands = extract_build_rs_commands();
    assert!(!commands.is_empty());
    let missing: Vec<String> = commands
        .iter()
        .map(|command| allow_permission_for(command))
        .filter(|permission| !permissions.contains(permission.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "Missing capability permissions for build.rs commands: {missing:?}"
    );
}
