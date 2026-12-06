use std::env;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use watchit_mobile_lib::server::{Store, display_url, parse_url};

fn temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    env::temp_dir().join(format!("watchit-mobile-{label}-{nanos}"))
}

#[test]
fn accepts_lan_http_and_tailscale_https_urls() {
    let lan = parse_url("  http://192.168.1.42:3000/  ").unwrap();
    assert_eq!(display_url(&lan), "http://192.168.1.42:3000");

    let tailscale = parse_url("https://media.tail1234.ts.net").unwrap();
    assert_eq!(display_url(&tailscale), "https://media.tail1234.ts.net");
}

#[test]
fn rejects_invalid_or_non_http_urls() {
    assert!(parse_url("").is_err());
    assert!(parse_url("   ").is_err());
    assert!(parse_url("192.168.1.42:3000").is_err());
    assert!(parse_url("file:///etc/passwd").is_err());
    assert!(parse_url("javascript:alert(1)").is_err());
}

#[test]
fn saves_loads_and_clears_server_url() {
    let dir = temp_dir("store");
    let store = Store::new(&dir);
    assert!(store.load().is_none());

    let url = parse_url("https://watchit.tailnet.ts.net/").unwrap();
    store.save(&url).unwrap();
    assert_eq!(display_url(&store.load().unwrap()), "https://watchit.tailnet.ts.net");

    store.clear().unwrap();
    assert!(store.load().is_none());
    store.clear().unwrap();

    fs::remove_dir_all(&dir).ok();
}
