use serde::Deserialize;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Deserialize)]
struct ReleaseResponse {
    tag_name: String,
    html_url: String,
}

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    UpToDate,
    Available { version: String, url: String },
    Error(String),
}

pub fn check_for_updates(repo: &str) -> UpdateStatus {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = ureq::get(&url)
        .set("User-Agent", "FeatherRPC")
        .set("Accept", "application/vnd.github+json")
        .call();

    match resp {
        Ok(r) => match r.into_json::<ReleaseResponse>() {
            Ok(rel) => {
                let latest = rel.tag_name.trim_start_matches('v').to_string();
                if latest != CURRENT_VERSION && !latest.is_empty() {
                    UpdateStatus::Available {
                        version: latest,
                        url: rel.html_url,
                    }
                } else {
                    UpdateStatus::UpToDate
                }
            }
            Err(e) => UpdateStatus::Error(format!("Parse error: {e}")),
        },
        Err(ureq::Error::Status(404, _)) => UpdateStatus::UpToDate, // No releases published yet
        Err(e) => UpdateStatus::Error(format!("Network error: {e}")),
    }
}
