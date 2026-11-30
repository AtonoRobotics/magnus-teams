//! How a message says it can be unsubscribed from, read from its own
//! headers: `List-Unsubscribe` (RFC 2369), a list of URIs each in angle
//! brackets, and `List-Unsubscribe-Post: List-Unsubscribe=One-Click`
//! (RFC 8058), which says one POST to its https URI unsubscribes with no
//! page to visit. Bulk mail carries them in its headers whatever its body
//! says, so the way out is found even when the body's footer is not read.
//! Gmail and Outlook both give a message's headers as `{name, value}`.

use serde_json::{json, Value};

/// The most URIs of each kind kept from one message.
const MAX_URIS_PER_KIND: usize = 4;
/// The longest URI kept; a longer one is left out, not cut.
const MAX_URI_CHARS: usize = 2048;

/// What `List-Unsubscribe-Post` says when one POST unsubscribes (RFC 8058).
const ONE_CLICK: &str = "List-Unsubscribe=One-Click";

/// `{"https": [urls], "mailto": [mailto URIs], "one_click": bool}` from a
/// message's headers, or None when it names no way to unsubscribe. A mailto
/// URI is kept whole (`mailto:leave@example.com?subject=unsubscribe`): its
/// subject or body is often what the list reads. `one_click` is true only
/// when the sender asked for it and gave an https URI to POST to.
pub fn unsubscribe(headers: &Value) -> Option<Value> {
    let values = |name: &str| -> Vec<&str> {
        headers.as_array().into_iter().flatten().filter(|h| h["name"].as_str().is_some_and(|n| n.trim().eq_ignore_ascii_case(name))).filter_map(|h| h["value"].as_str()).collect()
    };
    let list = values("List-Unsubscribe");
    if list.is_empty() {
        return None;
    }
    let (mut https, mut mailto) = (Vec::new(), Vec::new());
    for uri in list.iter().copied().flat_map(uris) {
        let lower = uri.to_ascii_lowercase();
        if lower.starts_with("https://") && uri.len() > "https://".len() && https.len() < MAX_URIS_PER_KIND && !https.contains(&uri) {
            https.push(uri);
        } else if lower.starts_with("mailto:") && uri.contains('@') && mailto.len() < MAX_URIS_PER_KIND && !mailto.contains(&uri) {
            mailto.push(uri);
        }
    }
    if https.is_empty() && mailto.is_empty() {
        return None;
    }
    let one_click = !https.is_empty() && values("List-Unsubscribe-Post").iter().any(|v| v.trim().eq_ignore_ascii_case(ONE_CLICK));
    Some(json!({ "https": https, "mailto": mailto, "one_click": one_click }))
}

/// The URIs of one `List-Unsubscribe` value: each `<...>`, its whitespace
/// and folding dropped (RFC 2369: whitespace in a URI is ignored), and
/// anything after a URI's closing bracket up to the next comma (a comment)
/// skipped. A value with no brackets at all, as some senders write it, is
/// read as a comma-separated list. An unclosed `<` runs to the end.
fn uris(value: &str) -> Vec<String> {
    let clean = |s: &str| -> Option<String> {
        let u: String = s.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect();
        (!u.is_empty() && u.chars().count() <= MAX_URI_CHARS && !u.contains(['<', '>', '"'])).then_some(u)
    };
    if !value.contains('<') {
        return value.split(',').filter_map(clean).collect();
    }
    let mut out = Vec::new();
    let mut rest = value;
    while let Some(open) = rest.find('<') {
        let after = &rest[open + 1..];
        match after.find('>') {
            Some(close) => {
                out.extend(clean(&after[..close]));
                rest = &after[close + 1..];
            }
            None => {
                out.extend(clean(after));
                break;
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "../../../tests/brokered-kit/unsubscribe.rs"]
mod tests;
