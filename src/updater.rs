use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::process::Command;
use std::time::Duration;

const INSTALLER_SUFFIX: &str = "-windows-x64-setup.exe";
const UPDATE_SIGNING_PUBLIC_KEY_B64: &str = include_str!("../keys/update-signing.pub");
/// RFC 8410 DER SPKI prefix for a 32-byte raw Ed25519 public key.
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_SIG_BYTES: usize = 16 * 1024;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ReleaseResponse {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub sha256_digest: Option<String>,
    pub checksums_url: Option<String>,
    pub checksums_sig_url: Option<String>,
}

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    UpToDate,
    Available(UpdateInfo),
    Error,
}

fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver_tuple(current), parse_semver_tuple(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

fn is_allowed_download_url(repo: &str, url: &str) -> bool {
    let trimmed = url.trim();
    let repo_prefix = format!("https://github.com/{repo}/releases/download/");
    trimmed.starts_with(&repo_prefix)
        || trimmed.starts_with("https://objects.githubusercontent.com/")
        || trimmed.starts_with("https://release-assets.githubusercontent.com/")
}

fn sanitize_asset_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn verify_ed25519_signature(
    manifest: &[u8],
    sig_b64: &str,
    spki_pub_b64: &str,
) -> Result<(), String> {
    let spki = BASE64_STANDARD
        .decode(spki_pub_b64.trim())
        .map_err(|_| "Embedded Ed25519 public key is invalid base64".to_string())?;
    if spki.len() != 44 || spki[..12] != ED25519_SPKI_PREFIX {
        return Err("Embedded Ed25519 public key has unexpected DER SPKI header".into());
    }
    let sig = BASE64_STANDARD
        .decode(sig_b64.trim())
        .map_err(|_| "Update manifest signature is invalid base64".to_string())?;
    UnparsedPublicKey::new(&ED25519, &spki[12..])
        .verify(manifest, &sig)
        .map_err(|_| "Ed25519 signature verification failed for release checksums".into())
}

fn parse_checksum_for_asset(manifest: &str, asset_name: &str) -> Option<String> {
    for line in manifest.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(asset_name)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn read_bounded(resp: ureq::Response, max_bytes: usize, label: &str) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    resp.into_reader()
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Failed to read {label}: {e}"))?;
    if buf.len() > max_bytes {
        return Err(format!("{label} exceeded maximum allowed size"));
    }
    Ok(buf)
}

fn fetch_verified_manifest_hash(
    agent: &ureq::Agent,
    repo: &str,
    checksums_url: &str,
    sig_url: &str,
    asset_name: &str,
) -> Result<String, String> {
    if !is_allowed_download_url(repo, checksums_url) || !is_allowed_download_url(repo, sig_url) {
        return Err("Checksums URL points outside the official FeatherRPC repository".into());
    }

    let sums_res = agent
        .get(checksums_url)
        .set("User-Agent", &format!("FeatherRPC/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Failed to fetch release checksums: {e}"))?;
    if !is_allowed_download_url(repo, sums_res.get_url()) {
        return Err("Checksums download redirected to an untrusted host".into());
    }
    let manifest_bytes = read_bounded(sums_res, MAX_MANIFEST_BYTES, "release checksums")?;

    let sig_res = agent
        .get(sig_url)
        .set("User-Agent", &format!("FeatherRPC/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Failed to fetch checksum signature: {e}"))?;
    if !is_allowed_download_url(repo, sig_res.get_url()) {
        return Err("Signature download redirected to an untrusted host".into());
    }
    let sig_bytes = read_bounded(sig_res, MAX_SIG_BYTES, "checksum signature")?;
    let sig_text = std::str::from_utf8(&sig_bytes)
        .map_err(|_| "Checksum signature is not valid UTF-8".to_string())?;

    // Verify Ed25519 signature BEFORE trusting or parsing the checksum manifest.
    verify_ed25519_signature(&manifest_bytes, sig_text, UPDATE_SIGNING_PUBLIC_KEY_B64)?;

    let manifest_text = std::str::from_utf8(&manifest_bytes)
        .map_err(|_| "Release checksums manifest is not valid UTF-8".to_string())?;
    parse_checksum_for_asset(manifest_text, asset_name)
        .ok_or_else(|| format!("Signed manifest does not contain a checksum for {asset_name}"))
}

fn to_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn check_for_updates(repo: &str) -> UpdateStatus {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .build();
    let resp = agent
        .get(&url)
        .set("User-Agent", &format!("FeatherRPC/{CURRENT_VERSION}"))
        .set("Accept", "application/vnd.github+json")
        .call();

    match resp {
        Ok(r) => match r.into_json::<ReleaseResponse>() {
            Ok(rel) => {
                let latest = rel
                    .tag_name
                    .trim()
                    .trim_start_matches(['v', 'V'])
                    .to_string();
                if is_newer_version(CURRENT_VERSION, &latest) {
                    let find_asset_url = |target_name: &str| -> Option<String> {
                        rel.assets.iter().find_map(|asset| {
                            if asset.name.eq_ignore_ascii_case(target_name)
                                && is_allowed_download_url(repo, &asset.browser_download_url)
                            {
                                Some(asset.browser_download_url.clone())
                            } else {
                                None
                            }
                        })
                    };
                    let checksums_url = find_asset_url("checksums-sha256.txt");
                    let checksums_sig_url = find_asset_url("checksums-sha256.txt.sig");

                    let exe_asset = rel
                        .assets
                        .into_iter()
                        .find(|a| a.name.to_ascii_lowercase().ends_with(INSTALLER_SUFFIX));
                    let (asset_name, download_url, sha256_digest) = match exe_asset {
                        Some(a) => {
                            let url = is_allowed_download_url(repo, &a.browser_download_url)
                                .then_some(a.browser_download_url);
                            let digest = a
                                .digest
                                .and_then(|d| d.strip_prefix("sha256:").map(|s| s.to_lowercase()));
                            (Some(a.name), url, digest)
                        }
                        None => (None, None, None),
                    };

                    let release_url = if rel.html_url.starts_with("https://github.com/") {
                        rel.html_url
                    } else {
                        format!("https://github.com/{repo}/releases/latest")
                    };

                    UpdateStatus::Available(UpdateInfo {
                        version: latest,
                        url: release_url,
                        download_url,
                        asset_name,
                        sha256_digest,
                        checksums_url,
                        checksums_sig_url,
                    })
                } else {
                    UpdateStatus::UpToDate
                }
            }
            Err(_) => UpdateStatus::Error,
        },
        Err(ureq::Error::Status(404, _)) => UpdateStatus::UpToDate,
        Err(_) => UpdateStatus::Error,
    }
}

fn updates_dir() -> std::path::PathBuf {
    crate::config::config_dir().join("updates")
}

/// Removes leftover installers / `.old` / `.part` artifacts from a previous update.
pub fn cleanup_old_binary() {
    let _ = fs::remove_dir_all(updates_dir());
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(exe.with_extension("exe.old"));
        let _ = fs::remove_file(exe.with_extension("exe.part"));
    }
}

/// Downloads the NSIS installer from GitHub, verifies Ed25519 manifest (when signed) or
/// release SHA-256 digest (failing closed if neither is available), checks PE header,
/// then runs it silently (`/S /UPDATE /R`: silent, keep data, relaunch). The caller must
/// exit the app right after this returns `Ok`.
pub fn download_and_apply_update(repo: &str, info: &UpdateInfo) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    let url = info
        .download_url
        .as_deref()
        .filter(|u| is_allowed_download_url(repo, u))
        .ok_or_else(|| "No trusted installer asset URL in release".to_string())?;

    let fallback_name = format!("FeatherRPC-{}-windows-x64-setup.exe", info.version);
    let asset_name = info.asset_name.as_deref().unwrap_or(&fallback_name);
    let safe_name = sanitize_asset_name(asset_name);

    let dir = updates_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(&safe_name);
    let part_path = dir.join("installer.part");

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .build();

    let expected_sha256 = match (info.checksums_url.as_deref(), info.checksums_sig_url.as_deref()) {
        (Some(sums_url), Some(sig_url)) => {
            Some(fetch_verified_manifest_hash(&agent, repo, sums_url, sig_url, asset_name)?)
        }
        _ => info.sha256_digest.clone(),
    };
    let expected_sha256 = expected_sha256.ok_or_else(|| {
        "Release is missing both a signed checksum manifest and SHA-256 digest; refusing unverified install".to_string()
    })?;

    let resp = agent
        .get(url)
        .set("User-Agent", &format!("FeatherRPC/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    if !is_allowed_download_url(repo, resp.get_url()) {
        return Err("Installer download redirected to an untrusted host".into());
    }

    let mut reader = resp.into_reader();
    let mut out = File::create(&part_path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16384];
    let mut total: usize = 0;
    let mut header = [0u8; 2];

    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            e.to_string()
        })?;
        if n == 0 {
            break;
        }
        if total < 2 {
            for (i, &b) in buf[..n].iter().take(2 - total).enumerate() {
                header[total + i] = b;
            }
        }
        if let Err(e) = out.write_all(&buf[..n]) {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err(e.to_string());
        }
        hasher.update(&buf[..n]);
        total += n;
    }
    out.flush().map_err(|e| e.to_string())?;
    drop(out);

    if total < 2 || &header != b"MZ" {
        let _ = fs::remove_file(&part_path);
        return Err("Downloaded asset is not a valid Windows executable".into());
    }

    let actual = to_hex_lower(&hasher.finalize());
    if !actual.eq_ignore_ascii_case(&expected_sha256) {
        let _ = fs::remove_file(&part_path);
        return Err("Installer SHA-256 verification failed".into());
    }

    let _ = fs::remove_file(&dest);
    fs::rename(&part_path, &dest).map_err(|e| {
        let _ = fs::remove_file(&part_path);
        e.to_string()
    })?;

    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP so the installer outlives this process.
    Command::new(&dest)
        .args(["/S", "/UPDATE", "/R"])
        .creation_flags(0x0000_0008 | 0x0000_0200)
        .spawn()
        .map_err(|e| format!("Failed to launch installer: {e}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_tags_and_prereleases() {
        assert!(is_newer_version("1.0.0", "v1.5.0"));
        assert!(is_newer_version("1.5.0", "v1.10.0"));
        assert!(is_newer_version("1.5.0", "1.6.0-rc.1"));
        assert!(!is_newer_version("1.5.0", "v1.5.0"));
        assert!(!is_newer_version("1.6.0", "v1.5.0"));
        assert!(!is_newer_version("1.0.0", "invalid"));
    }

    #[test]
    fn download_url_allowlist_blocks_untrusted_origins() {
        assert!(is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "https://github.com/kuberbassi/FeatherRPC/releases/download/v1.5.0/FeatherRPC-1.5.0-windows-x64-setup.exe"
        ));
        assert!(is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "https://release-assets.githubusercontent.com/github-production-release-asset/456"
        ));
        assert!(!is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "https://github.com/other/repo/releases/download/v1.5.0/FeatherRPC-1.5.0-windows-x64-setup.exe"
        ));
        assert!(!is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "https://evil.example.com/feather-rpc.exe"
        ));
        assert!(!is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "http://github.com/kuberbassi/FeatherRPC/releases/download/v1.5.0/FeatherRPC-1.5.0-windows-x64-setup.exe"
        ));
    }

    #[test]
    fn embedded_ed25519_public_key_has_valid_spki_header() {
        let spki = BASE64_STANDARD
            .decode(UPDATE_SIGNING_PUBLIC_KEY_B64.trim())
            .unwrap();
        assert_eq!(spki.len(), 44);
        assert_eq!(&spki[..12], &ED25519_SPKI_PREFIX);
    }

    #[test]
    fn ed25519_manifest_verification_accepts_valid_and_rejects_tampered() {
        use ring::rand::SystemRandom;
        use ring::signature::{Ed25519KeyPair, KeyPair};

        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let mut spki = Vec::with_capacity(44);
        spki.extend_from_slice(&ED25519_SPKI_PREFIX);
        spki.extend_from_slice(kp.public_key().as_ref());
        let pub_b64 = BASE64_STANDARD.encode(&spki);

        let manifest = b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  FeatherRPC-1.6.4-windows-x64-setup.exe\n";
        let sig_b64 = BASE64_STANDARD.encode(kp.sign(manifest).as_ref());

        assert!(verify_ed25519_signature(manifest, &sig_b64, &pub_b64).is_ok());
        assert!(verify_ed25519_signature(b"tampered", &sig_b64, &pub_b64).is_err());
        assert!(verify_ed25519_signature(manifest, "not-base64!!!", &pub_b64).is_err());
        assert!(verify_ed25519_signature(manifest, &sig_b64, UPDATE_SIGNING_PUBLIC_KEY_B64).is_err());
    }

    #[test]
    fn parse_checksum_for_asset_matches_standard_and_binary_mode() {
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let upper = hash.to_ascii_uppercase();
        let manifest = format!(
            "{upper}  FeatherRPC-1.6.4-windows-x64-setup.exe\n{hash} *feather-rpc.exe\nshort  bad.exe\n"
        );
        assert_eq!(
            parse_checksum_for_asset(&manifest, "FeatherRPC-1.6.4-windows-x64-setup.exe").as_deref(),
            Some(hash)
        );
        assert_eq!(
            parse_checksum_for_asset(&manifest, "FEATHER-RPC.EXE").as_deref(),
            Some(hash)
        );
        assert!(parse_checksum_for_asset(&manifest, "bad.exe").is_none());
        assert!(parse_checksum_for_asset(&manifest, "other.exe").is_none());
    }

    #[test]
    fn sanitize_asset_name_strips_path_traversal() {
        assert_eq!(
            sanitize_asset_name("..\\..\\evil/setup.exe"),
            ".._.._evil_setup.exe"
        );
        assert_eq!(
            sanitize_asset_name("FeatherRPC-1.6.4-windows-x64-setup.exe"),
            "FeatherRPC-1.6.4-windows-x64-setup.exe"
        );
    }
}
