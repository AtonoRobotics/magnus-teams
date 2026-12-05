//! The desktop app's installer, at an address that stays the same from one
//! release to the next: the web app's Computers page and the website link
//! here to get the app onto a computer. It is production's installer for
//! everyone. An app given another channel moves to it when it updates.
use crate::api_error::{refuse, ApiResult};
use crate::kernel::Kernel;
use axum::{
    extract::{Path as UrlPath, State as AxState},
    http::{header, StatusCode},
    response::IntoResponse,
    routing::get,
    Router,
};
use serde_json::Value;
use std::sync::Arc;

/// The release manifest's name for each platform a person can ask for.
fn platform_key(platform: &str) -> Option<&'static str> {
    match platform {
        "windows" => Some("windows-x86_64"),
        "linux" => Some("linux-x86_64"),
        _ => None,
    }
}

/// The installer file the manifest names for `platform`, if it names one.
pub(crate) fn installer_file(manifest: &Value, platform: &str) -> Option<String> {
    let f = manifest["platforms"][platform_key(platform)?]["file"].as_str()?;
    (!f.is_empty() && !f.contains("..") && f.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))).then(|| f.to_string())
}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/updates/desktop/download/{platform}", get(download))
}

/// Sends the browser on to the current installer, where the file is served.
async fn download(AxState(k): AxState<Arc<Kernel>>, UrlPath(platform): UrlPath<String>) -> ApiResult {
    let manifest = crate::update::production_release(&k.cfg);
    let Some(file) = manifest.as_ref().and_then(|m| installer_file(m, &platform)) else {
        return refuse(StatusCode::NOT_FOUND, "no installer for that system yet");
    };
    let to = format!("/v1/updates/desktop/files/{file}");
    Ok((StatusCode::FOUND, [(header::LOCATION, to), (header::CACHE_CONTROL, "no-store".to_string())]).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_system_gets_its_own_installer_and_nothing_else() {
        let m = json!({ "platforms": {
            "windows-x86_64": { "file": "Magnus_0.7.1_x64-setup.exe" },
            "linux-x86_64": { "file": "Magnus_0.7.1_amd64.AppImage" },
        }});
        assert_eq!(installer_file(&m, "windows").as_deref(), Some("Magnus_0.7.1_x64-setup.exe"));
        assert_eq!(installer_file(&m, "linux").as_deref(), Some("Magnus_0.7.1_amd64.AppImage"));
        assert_eq!(installer_file(&m, "macos"), None);
        assert_eq!(installer_file(&json!({}), "windows"), None);
        for bad in ["../latest.json", "a/b.exe", r"a\b.exe", "a.exe?x=1", "a.exe#frag", "a b.exe", ""] {
            let odd = json!({ "platforms": { "windows-x86_64": { "file": bad } } });
            assert_eq!(installer_file(&odd, "windows"), None, "should reject {bad:?}");
        }
    }
}
