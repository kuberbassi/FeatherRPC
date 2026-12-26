use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::process::Command;
use std::time::Duration;

const INSTALLER_SUFFIX: &str = "-windows-x64-setup.exe";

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
        || trimmed.starts_with("https://release-assets.githubusercontent.com/")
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
                        .find(|a| a.name.to_ascii_lowercase().ends_with(INSTALLER_SUFFIX));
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

/// Downloads the NSIS installer from GitHub, verifies PE header + SHA-256, then runs it
/// silently (`/S /UPDATE /R`: silent, keep data, relaunch). The caller must exit the app
/// right after this returns `Ok`.
pub fn download_and_apply_update(repo: &str, info: &UpdateInfo) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    let url = info
        .download_url
        .as_deref()
        .filter(|u| is_allowed_download_url(repo, u))
        .ok_or_else(|| "No trusted installer asset URL in release".to_string())?;

    let dir = updates_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(format!("FeatherRPC-{}-windows-x64-setup.exe", info.version));
    let part_path = dir.join("installer.part");

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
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

    if let Some(expected) = &info.sha256_digest {
        let actual = to_hex_lower(&hasher.finalize());
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = fs::remove_file(&part_path);
            return Err("Installer SHA-256 verification failed".into());
        }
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
        assert!(!is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "https://evil.example.com/feather-rpc.exe"
        ));
        assert!(!is_allowed_download_url(
            "kuberbassi/FeatherRPC",
            "http://github.com/kuberbassi/FeatherRPC/releases/download/v1.5.0/FeatherRPC-1.5.0-windows-x64-setup.exe"
        ));
    }
}
