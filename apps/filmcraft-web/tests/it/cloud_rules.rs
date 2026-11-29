//! The cloud workspace's pure rules (the manifest shapes, the proxy-currency rule, the OPFS
//! cache name). They are pure, so they run natively even though the rest of the crate is
//! wasm32-only.

#[path = "../../src/cloud_rules.rs"]
mod rules;

use rules::{AssetShape, Invalid, MAX_ASSET_BYTES, ProxyShape};

fn etag(digest: &str) -> String {
    format!("sha256-{digest}")
}

const HEX64: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const OTHER64: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

fn asset(id: &str) -> AssetShape {
    AssetShape { id: id.into(), source_name: "clip.mp4".into(), source_size: 1 << 20, source_etag: etag(HEX64), proxy: None }
}

#[test]
fn a_well_formed_entry_passes() {
    assert_eq!(rules::validate_asset(&asset("a-b_3")), Ok(()));
    let mut with_proxy = asset("id");
    with_proxy.proxy = Some(ProxyShape { name: "clip-proxy.mp4".into(), size: 1 << 18, etag: etag(OTHER64), source_etag: None });
    assert_eq!(rules::validate_asset(&with_proxy), Ok(()));
}

#[test]
fn ids_outside_the_shape_are_refused() {
    for id in ["", "a".repeat(97).as_str(), "has/slash", "has\\slash", "has space", "häsch"] {
        assert_eq!(rules::validate_asset(&asset(id)), Err(Invalid::Id), "{id:?}");
    }
    assert!(rules::valid_id("A-b_0"), "letters, digits, hyphens, underscores");
    assert!(rules::valid_id(&"-".repeat(96)), "hyphens are fine at length 96");
    assert!(rules::valid_id(&"a".repeat(96)), "length 96 is the cap");
}

#[test]
fn source_metadata_is_checked() {
    let mut a = asset("id");
    a.source_name = "".into();
    assert_eq!(rules::validate_asset(&a), Err(Invalid::Source));
    a.source_name = "a/b".into();
    assert_eq!(rules::validate_asset(&a), Err(Invalid::Source));
    a.source_name = "..".into();
    assert_eq!(rules::validate_asset(&a), Err(Invalid::Source));
    a.source_name = "has\tcontrol".into();
    assert_eq!(rules::validate_asset(&a), Err(Invalid::Source));
    a.source_name = "ok.mp4".into();
    a.source_etag = "md5-0123".into();
    assert_eq!(rules::validate_asset(&a), Err(Invalid::Source));
    a.source_etag = etag("tooshort");
    assert_eq!(rules::validate_asset(&a), Err(Invalid::Source));
    a.source_etag = format!("sha256-{}", "g".repeat(64));
    assert_eq!(rules::validate_asset(&a), Err(Invalid::Source), "not hex");
    a.source_etag = etag(HEX64);
    a.source_size = MAX_ASSET_BYTES + 1;
    assert_eq!(rules::validate_asset(&a), Err(Invalid::Source));
    a.source_size = MAX_ASSET_BYTES;
    assert_eq!(rules::validate_asset(&a), Ok(()));
}

#[test]
fn proxy_metadata_is_checked_when_present() {
    let bad = |proxy: ProxyShape| {
        let mut a = asset("id");
        a.proxy = Some(proxy);
        rules::validate_asset(&a)
    };
    assert_eq!(bad(ProxyShape { name: "".into(), size: 1, etag: etag(HEX64), source_etag: None }), Err(Invalid::Proxy));
    assert_eq!(bad(ProxyShape { name: "p.mp4".into(), size: 1, etag: "nope".into(), source_etag: None }), Err(Invalid::Proxy));
    assert_eq!(bad(ProxyShape { name: "p.mp4".into(), size: MAX_ASSET_BYTES + 1, etag: etag(HEX64), source_etag: None }), Err(Invalid::Proxy));
    // a recorded source etag must itself be well-formed; a well-formed one that simply does not
    // match makes the proxy stale, not invalid
    assert_eq!(bad(ProxyShape { name: "p.mp4".into(), size: 1, etag: etag(HEX64), source_etag: Some("wrong".into()) }), Err(Invalid::Proxy));
    assert_eq!(bad(ProxyShape { name: "p.mp4".into(), size: 1, etag: etag(HEX64), source_etag: Some(etag(OTHER64)) }), Ok(()));
}

#[test]
fn a_proxy_is_current_only_against_the_exact_source_version() {
    let source = etag(HEX64);
    assert!(rules::proxy_is_current(Some(&source), &source));
    assert!(!rules::proxy_is_current(Some(&source), &etag("ffffffff")), "a different source version");
    assert!(!rules::proxy_is_current(None, &source), "no recorded provenance is never current");
}

#[test]
fn the_cache_name_keys_on_both_versions_and_sanitizes_the_extension() {
    let name = rules::proxy_file_name("asset-1", &etag("cafe"), &etag("babe"), "clip proxy.mp4");
    assert_eq!(name, "asset-1-cafe-babe.mp4");
    // no extension at all: the fixed marker, never part of the input
    assert_eq!(rules::proxy_file_name("a", &etag("cafe"), &etag("babe"), "clipproxy"), "a-cafe-babe.media");
    // a hostile extension: the last dot's segment, filtered to safe ascii and capped
    let hostile = rules::proxy_file_name("a", &etag("cafe"), &etag("babe"), "x./../../weird\tname.mp4.gz.exe");
    assert_eq!(hostile, "a-cafe-babe.exe", "separators and controls drop, 16 chars max: {hostile}");
    // etags that lost their prefix degrade to a marker instead of passing through
    assert_eq!(rules::proxy_file_name("a", "not-an-etag", &etag("babe"), "p.mp4"), "a-unknown-babe.mp4");
}

#[test]
fn loopback_hosts_are_the_loopback_names_and_ranges() {
    for host in ["localhost", "127.0.0.1", "127.42.0.9", "::1", "[::1]"] {
        assert!(rules::is_loopback_host(host), "{host}");
    }
    for host in ["example.com", "10.0.0.1", "192.168.1.1", "127.0.0.1.example.com", "localhost.evil"] {
        assert!(!rules::is_loopback_host(host), "{host}");
    }
}
