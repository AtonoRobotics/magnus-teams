//! The view site (`[server] view_origin`), served by this server beside its
//! own address (`decisions/2026-12-05-views-on-a-site-of-their-own.md`).
//!
//! A request to a view host is answered here, before anything else runs:
//! the one-time page of a view held for that host (`frames::serve_on`), and
//! nothing else, not the app, the API or a sign-in. Like the server's own
//! frame pages, it needs no sign-in or paired device: its address is long,
//! works once and soon stops working. Only the Magnus page that asked for it
//! may frame it (`ancestors`). Every other request goes on, and the app's
//! page is let frame the view hosts.
use super::frames;
use crate::api::err;
use crate::kernel::Kernel;
use crate::view_origin::ViewOrigin;
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use std::sync::Arc;

/// The desktop app's own pages, which frame views as the server's page does.
const DESKTOP_PAGES: &str = "tauri://localhost http://tauri.localhost https://tauri.localhost";

/// The id of the page a request asks for, when it asks for one.
fn page_id<'a>(method: &Method, path: &'a str) -> Option<&'a str> {
    let id = path.strip_prefix(frames::PAGES)?;
    (method == Method::GET && !id.is_empty() && !id.contains('/')).then_some(id)
}

/// An https origin, from an address or a `Host`, as a policy may name it:
/// nothing that is not a host and port gets through.
fn https_origin(at: &str) -> Option<String> {
    let u = match at.contains("://") {
        true => url::Url::parse(at),
        false => url::Url::parse(&format!("https://{at}")),
    }
    .ok()?;
    let o = u.origin().ascii_serialization();
    // A URL host may hold `;`, `'` or `*`, which would end or widen the policy.
    let plain = o.strip_prefix("https://").is_some_and(|h| !h.is_empty() && h.bytes().all(|c| c.is_ascii_alphanumeric() || b".-:[]".contains(&c)));
    plain.then_some(o)
}

/// Who may frame a view's page: the server's page at its public address,
/// at `here` (the `Host` the page that asked for it reached the server
/// by, such as a LAN address), and the desktop app's.
pub(super) fn ancestors(k: &Kernel, here: Option<&str>) -> String {
    let public = k.cfg.server.public_url.as_ref().and_then(|u| https_origin(u.as_str()));
    let mut all: Vec<String> = public.into_iter().chain(here.and_then(https_origin)).collect();
    all.dedup();
    all.push(DESKTOP_PAGES.to_string());
    all.join(" ")
}

/// The app's page, let frame the view hosts too; any other answer as it is.
fn framing(mut r: Response, site: &ViewOrigin) -> Response {
    let is_page = r.headers().get(header::CONTENT_SECURITY_POLICY).is_some_and(|v| v == super::assets::UI_CSP);
    if !is_page {
        return r;
    }
    if let Ok(v) = HeaderValue::from_str(&super::assets::ui_csp_framing(&site.frame_src())) {
        r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, v);
    }
    r
}

pub(crate) async fn gate(State(k): State<Arc<Kernel>>, req: Request, next: Next) -> Response {
    let Some(site) = k.cfg.server.view_origin.clone() else { return next.run(req).await };
    // HTTP/1.1 names the host in `Host`, HTTP/2 in the address itself.
    let named = req.headers().get(header::HOST).and_then(|v| v.to_str().ok()).or_else(|| req.uri().host());
    let host = named.map(|h| h.split(':').next().unwrap_or_default().to_ascii_lowercase()).unwrap_or_default();
    if site.serves(&host) {
        return match page_id(req.method(), req.uri().path()) {
            Some(id) => frames::serve_on(&host, id),
            None => err(StatusCode::NOT_FOUND, "nothing is served here"),
        };
    }
    framing(next.run(req).await, &site)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view host answers only a page's one-time address, and only to GET.
    #[test]
    fn a_view_host_answers_only_a_page() {
        assert_eq!(page_id(&Method::GET, "/v1/ui/frames/frame_abc"), Some("frame_abc"));
        for (m, p) in [
            (Method::POST, "/v1/ui/frames/frame_abc"),
            (Method::GET, "/v1/ui/frames/"),
            (Method::GET, "/v1/ui/frames/a/b"),
            (Method::GET, "/"),
            (Method::GET, "/v1/tasks"),
            (Method::GET, "/v1/ui/frames"),
        ] {
            assert_eq!(page_id(&m, p), None, "{m} {p}");
        }
    }

    /// Only a host and port reach a view page's `frame-ancestors`.
    #[test]
    fn only_an_origin_may_frame_a_view() {
        assert_eq!(https_origin("https://magnus.pyrallon.ai/").as_deref(), Some("https://magnus.pyrallon.ai"));
        assert_eq!(https_origin("192.168.1.20:7700").as_deref(), Some("https://192.168.1.20:7700"));
        assert_eq!(https_origin("magnus.local").as_deref(), Some("https://magnus.local"));
        assert_eq!(https_origin("strix:7700").as_deref(), Some("https://strix:7700"));
        for bad in ["a b", "x;script-src", "x; script-src *", "x'", "*.example", "", "http://plain.example", "x,y"] {
            assert_eq!(https_origin(bad), None, "{bad}");
        }
    }

    /// The app's page is let frame the view hosts; a page with a policy of
    /// its own keeps it.
    #[test]
    fn only_the_apps_page_is_let_frame_the_view_hosts() {
        let site = ViewOrigin::parse("https://*.magnusviews.example").unwrap();
        let with = |csp: &str| {
            let mut r = Response::new(axum::body::Body::empty());
            r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_str(csp).unwrap());
            framing(r, &site).headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap().to_string()
        };
        assert!(with(super::super::assets::UI_CSP).contains("frame-src 'self' about: blob: https://*.magnusviews.example;"));
        assert_eq!(with("default-src 'none'"), "default-src 'none'");
    }
}
