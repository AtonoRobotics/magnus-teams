//! The microphone, for talking with Magnus. The app's own window may use
//! it: the person asked for that by pressing talk or record, and the
//! system's own privacy switch still applies. Anything else the webview
//! is asked for gets the webview's usual answer. Pages Magnus makes run in
//! frames of their own origin, which the webview never lets ask for it.
//! On Linux the webview has no media at all until it is turned on.
use tauri::webview::{PermissionKind, PermissionResponse};
use tauri::{Runtime, Webview};

/// The app's one window.
const MAIN: &str = "main";

pub(crate) fn decide<R: Runtime>(webview: Webview<R>, kind: PermissionKind) -> PermissionResponse {
    answer(webview.label(), &kind)
}

fn answer(label: &str, kind: &PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Microphone if label == MAIN => PermissionResponse::Allow,
        _ => PermissionResponse::Default,
    }
}

/// WebKitGTK offers no microphone to a page unless media streams are on.
#[cfg(target_os = "linux")]
pub(crate) fn turn_on(app: &tauri::App) {
    use tauri::Manager;
    use webkit2gtk::{SettingsExt, WebViewExt};
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.with_webview(|p| {
            if let Some(settings) = WebViewExt::settings(&p.inner()) {
                settings.set_enable_media_stream(true);
            }
        });
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn turn_on(_: &tauri::App) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_apps_own_window_gets_the_microphone_and_nothing_else_changes() {
        assert!(matches!(answer(MAIN, &PermissionKind::Microphone), PermissionResponse::Allow));
        assert!(matches!(answer("other", &PermissionKind::Microphone), PermissionResponse::Default));
        assert!(matches!(answer(MAIN, &PermissionKind::Camera), PermissionResponse::Default));
        assert!(matches!(answer(MAIN, &PermissionKind::Geolocation), PermissionResponse::Default));
    }
}
