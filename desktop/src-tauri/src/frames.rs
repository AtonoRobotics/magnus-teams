//! Pages that run scripts, each served once from its own scheme under a
//! fixed content security policy. A `srcdoc` frame would take the app's.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::http::{header, Response, StatusCode};
use tauri::State;

pub const SCHEME: &str = "magnus-frame";
const HTML_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'; base-uri 'none'";
const SANDBOX: &str = "sandbox allow-scripts";
const MAX_FRAME_BYTES: usize = 2 * 1024 * 1024;
const MAX_PENDING_FRAMES: usize = 64;
const FRAME_LIFETIME_SECS: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Frames(Mutex<HashMap<String, (Instant, String, String)>>);

impl Frames {
    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }

    fn insert_html(&self, html: String) -> Result<String, String> {
        if html.len() > MAX_FRAME_BYTES {
            return Err(format!("that page exceeds {MAX_FRAME_BYTES} bytes"));
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        let policy = format!("{HTML_CSP}; {SANDBOX}");
        let mut map = self.0.lock().map_err(|e| e.to_string())?;
        map.retain(|_, (at, _, _)| at.elapsed() < FRAME_LIFETIME_SECS);
        if map.len() >= MAX_PENDING_FRAMES {
            if let Some(oldest) = map.iter().min_by_key(|(_, (at, _, _))| *at).map(|(k, _)| k.clone()) {
                map.remove(&oldest);
            }
        }
        map.insert(id.clone(), (Instant::now(), policy, html));
        Ok(id)
    }

    fn take(&self, path: &str) -> Option<(String, String)> {
        let mut map = self.0.lock().ok()?;
        map.retain(|_, (at, _, _)| at.elapsed() < FRAME_LIFETIME_SECS);
        map.remove(path.trim_start_matches('/')).map(|(_, policy, html)| (policy, html))
    }
}

#[tauri::command]
pub fn sandbox_frame(frames: State<'_, Frames>, html: String, csp: Option<String>) -> Result<String, String> {
    let _ = csp;
    let id = frames.insert_html(html)?;
    Ok(if cfg!(windows) { format!("http://{SCHEME}.localhost/{id}") } else { format!("{SCHEME}://localhost/{id}") })
}

/// The page, the first time it is asked for.
pub fn serve(frames: &Frames, path: &str) -> Response<Vec<u8>> {
    let found = frames.take(path);
    let built = match found {
        Some((policy, html)) => Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CONTENT_SECURITY_POLICY, policy)
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::REFERRER_POLICY, "no-referrer")
            .body(html.into_bytes()),
        None => Response::builder().status(StatusCode::NOT_FOUND).header(header::CACHE_CONTROL, "no-store").body(Vec::new()),
    };
    built.unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_enforce_fixed_csp_bounds_one_time_claim_and_clear() {
        let frames = Frames::default();
        let id = frames.insert_html("<p>ok</p>".into()).unwrap();
        let resp = serve(&frames, &format!("/{id}"));
        assert_eq!(resp.status(), StatusCode::OK);
        let csp = resp.headers().get(header::CONTENT_SECURITY_POLICY).unwrap().to_str().unwrap();
        assert!(csp.contains("default-src 'none'"));
        assert!(csp.contains("sandbox allow-scripts"));
        assert!(!csp.contains("allow-same-origin"));
        assert_eq!(resp.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
        assert_eq!(resp.headers().get(header::REFERRER_POLICY).unwrap(), "no-referrer");
        assert_eq!(serve(&frames, &format!("/{id}")).status(), StatusCode::NOT_FOUND);

        assert!(frames.insert_html("x".repeat(MAX_FRAME_BYTES + 1)).is_err());

        for i in 0..=MAX_PENDING_FRAMES {
            frames.insert_html(format!("<p>{i}</p>")).unwrap();
        }
        assert_eq!(frames.0.lock().unwrap().len(), MAX_PENDING_FRAMES);
        frames.clear();
        assert!(frames.0.lock().unwrap().is_empty());
    }
}
