use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::process::Command;
use std::time::Duration;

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
    pub sha256_digest: Option<String>,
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
                    let exe_asset = rel
                        .assets
                        .into_iter()
                        .find(|a| a.name.eq_ignore_ascii_case("feather-rpc.exe"));
                    let (download_url, sha256_digest) = match exe_asset {
                        Some(a) => (
                            Some(a.browser_download_url),
                            a.digest
                                .and_then(|d| d.strip_prefix("sha256:").map(|s| s.to_lowercase())),
                        ),
                        None => (None, None),
                    };
                    UpdateStatus::Available(UpdateInfo {
                        version: latest,
                        url: rel.html_url,
                        download_url,
                        sha256_digest,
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

/// Removes leftover `.old` / `.part` artifacts from a previous self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old_path = exe.with_extension("exe.old");
        let part_path = exe.with_extension("exe.part");
        let _ = fs::remove_file(old_path);
        let _ = fs::remove_file(part_path);
    }
}

/// Downloads the updated `feather-rpc.exe` from GitHub, verifies PE header + SHA-256,
/// swaps the running executable in-place, and spawns the new version.
pub fn download_and_apply_update(repo: &str, info: &UpdateInfo) -> Result<(), String> {
    let url = info
        .download_url
        .as_deref()
        .filter(|u| is_allowed_download_url(repo, u))
        .ok_or_else(|| "No trusted feather-rpc.exe asset URL in release".to_string())?;

    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let part_path = current_exe.with_extension("exe.part");
    let old_path = current_exe.with_extension("exe.old");

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .build();
    let resp = agent
        .get(url)
        .set("User-Agent", &format!("FeatherRPC/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;

    let mut reader = resp.into_reader();
    let mut out = File::create(&part_path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16384];
    let mut total: usize = 0;
    let mut header = [0u8; 2];
    let mut header_len: usize = 0;

    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            e.to_string()
        })?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if header_len < 2 {
                header[header_len] = b;
                header_len += 1;
            } else {
                break;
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

    if total == 0 || &header != b"MZ" {
        let _ = fs::remove_file(&part_path);
        return Err("Downloaded asset is not a valid Windows executable".into());
    }

    if let Some(expected) = &info.sha256_digest {
        let actual = to_hex_lower(&hasher.finalize());
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = fs::remove_file(&part_path);
            return Err("Executable SHA-256 verification failed".into());
        }
    }

    if old_path.exists() {
        let _ = fs::remove_file(&old_path);
    }

    // Windows allows renaming a running .exe in the same directory.
    fs::rename(&current_exe, &old_path).map_err(|e| {
        let _ = fs::remove_file(&part_path);
        format!("Failed to stage current binary: {e}")
    })?;

    if let Err(e) = fs::rename(&part_path, &current_exe) {
        let _ = fs::rename(&old_path, &current_exe);
        let _ = fs::remove_file(&part_path);
        return Err(format!("Failed to replace executable: {e}"));
    }

    if let Err(e) = Command::new(&current_exe).spawn() {
        let _ = fs::remove_file(&current_exe);
        let _ = fs::rename(&old_path, &current_exe);
        return Err(format!("Failed to launch updated binary: {e}"));
    }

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
            "https://github.com/kuberbassi/FeatherRPC/releases/download/v1.5.0/feather-rpc.exe"
        ));
        assert!(is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(!is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "https://evil.example.com/feather-rpc.exe"
        ));
        assert!(!is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "http://github.com/kuberbassi/FeatherRPC/releases/download/v1.5.0/feather-rpc.exe"
        ));
    }
}
