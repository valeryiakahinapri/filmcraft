//! The cloud workspace's pure rules (so they are tested natively in
//! `tests/it/cloud_rules.rs`; the fetch/OPFS glue lives in [`crate::cloud`]).
//!
//! The manifest a configured origin serves is untrusted input: its ids, names, etags and sizes
//! reach OPFS paths (`proxy_file_name`) and import decisions, so every entry is checked against
//! the same shapes the PoC server enforces before anything else uses it.

/// Matches the server's per-upload cap, applied to manifest entries here as a sanity bound.
pub const MAX_ASSET_BYTES: u64 = 8 << 30;

/// The server's `safe_asset_name` shape: 1-255 characters, no separators or control characters.
pub fn valid_asset_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.chars().any(|character| character == '/' || character == '\\' || character.is_control())
}

/// `sha256-<64 ascii hex>`, like the server's manifest validation.
pub fn valid_etag(etag: &str) -> bool {
    etag.strip_prefix("sha256-").is_some_and(|digest| digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// The asset-id shape both the client and the server enforce: 1–96 ASCII letters, digits,
/// hyphens, or underscores — too small to smuggle an OPFS path separator or traversal into.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 96 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// A proxy is current only while it was made from the source exactly as the manifest shows it:
/// its recorded `source_etag` must match the source's etag. `None` (a proxy uploaded before the
/// server recorded provenance) is never current.
pub fn proxy_is_current(proxy_source_etag: Option<&str>, source_etag: &str) -> bool {
    proxy_source_etag == Some(source_etag)
}

/// The hostname of a loopback origin (the PoC server binds loopback only; a host page can still
/// point the client anywhere, and that origin then controls the manifest and the file bytes).
/// `localhost`, IPv6 loopback, and a real dotted-quad IPv4 address whose first octet is 127: a
/// mere `127.` prefix is not enough (`127.0.0.1.example.com` is a public DNS name).
pub fn is_loopback_host(host: &str) -> bool {
    if matches!(host, "localhost" | "::1" | "[::1]") {
        return true;
    }
    let mut octets = host.split('.');
    let first = octets.next();
    let rest: Vec<&str> = octets.collect();
    let octet = |part: &str| !part.is_empty() && part.len() <= 3 && part.bytes().all(|byte| byte.is_ascii_digit()) && part.parse::<u8>().is_ok();
    first.is_some_and(|first| octet(first) && first.parse::<u8>() == Ok(127)) && rest.len() == 3 && rest.iter().all(|part| octet(part))
}

/// The OPFS name of an asset's cached proxy: `<asset id>-<source version>-<proxy version>.<ext>`,
/// keyed by both immutable versions so a changed source or proxy never reuses a stale cache entry
/// and the stale-entry sweep in `cache_proxy_for_source` can match the `<id>-` prefix safely.
/// Anything unexpected in the etags or the extension degrades to a fixed marker, never to part of
/// the input.
pub fn proxy_file_name(id: &str, source_etag: &str, proxy_etag: &str, proxy_name: &str) -> String {
    let source = source_etag.strip_prefix("sha256-").unwrap_or("unknown");
    let proxy_version = proxy_etag.strip_prefix("sha256-").unwrap_or("unknown");
    let extension: String = proxy_name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("media").chars().filter(char::is_ascii_alphanumeric).take(16).collect();
    let extension = if extension.is_empty() { "media".to_string() } else { extension };
    format!("{id}-{source}-{proxy_version}.{extension}")
}

/// One manifest entry's metadata, already parsed; the shapes are shared by the native tests.
#[derive(Clone, Debug, PartialEq)]
pub struct AssetShape {
    pub id: String,
    pub source_name: String,
    pub source_size: u64,
    pub source_etag: String,
    pub proxy: Option<ProxyShape>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProxyShape {
    pub name: String,
    pub size: u64,
    pub etag: String,
    pub source_etag: Option<String>,
}

/// Why a manifest entry is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    Id,
    Source,
    Proxy,
}

/// Validate one manifest entry against the shapes the server enforces. The proxy is optional,
/// but present means valid: its own metadata is checked, and a recorded source etag of the wrong
/// shape is refused (a well-formed one that does not match the source just makes the proxy not
/// current — stale, not invalid).
pub fn validate_asset(asset: &AssetShape) -> Result<(), Invalid> {
    if !valid_id(&asset.id) {
        return Err(Invalid::Id);
    }
    if !valid_asset_name(&asset.source_name) || !valid_etag(&asset.source_etag) || asset.source_size > MAX_ASSET_BYTES {
        return Err(Invalid::Source);
    }
    if let Some(proxy) = &asset.proxy
        && (!valid_asset_name(&proxy.name)
            || !valid_etag(&proxy.etag)
            || proxy.size > MAX_ASSET_BYTES
            || proxy.source_etag.as_deref().is_some_and(|etag| !valid_etag(etag)))
    {
        return Err(Invalid::Proxy);
    }
    Ok(())
}
