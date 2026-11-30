//! How a message says it can be unsubscribed from
//! (`brokered/kit/src/unsubscribe.rs`), kept with the repository's tests.

use super::*;

fn headers(pairs: &[(&str, &str)]) -> Value {
    Value::Array(pairs.iter().map(|(n, v)| json!({ "name": n, "value": v })).collect())
}

#[test]
fn one_click_needs_the_post_header_and_an_https_uri() {
    let h = headers(&[("List-Unsubscribe", "<https://news.example.com/u?id=42>"), ("List-Unsubscribe-Post", "List-Unsubscribe=One-Click")]);
    assert_eq!(unsubscribe(&h), Some(json!({ "https": ["https://news.example.com/u?id=42"], "mailto": [], "one_click": true })));
    // Without the post header it is a page to visit, not one click.
    let h = headers(&[("List-Unsubscribe", "<https://news.example.com/u?id=42>")]);
    assert_eq!(unsubscribe(&h).unwrap()["one_click"], false);
    // The post header with only a mailto has nothing to POST to.
    let h = headers(&[("List-Unsubscribe", "<mailto:leave@example.com>"), ("List-Unsubscribe-Post", "List-Unsubscribe=One-Click")]);
    assert_eq!(unsubscribe(&h).unwrap()["one_click"], false);
    // Any other post value is not one click.
    let h = headers(&[("List-Unsubscribe", "<https://x.example/u>"), ("List-Unsubscribe-Post", "List-Unsubscribe=Other")]);
    assert_eq!(unsubscribe(&h).unwrap()["one_click"], false);
}

#[test]
fn a_mailto_only_list_is_kept_whole_with_its_subject() {
    let h = headers(&[("list-unsubscribe", "<mailto:leave@lists.example.com?subject=unsubscribe>")]);
    assert_eq!(unsubscribe(&h), Some(json!({ "https": [], "mailto": ["mailto:leave@lists.example.com?subject=unsubscribe"], "one_click": false })));
}

#[test]
fn both_kinds_are_read_across_commas_whitespace_and_folding() {
    let h = headers(&[
        ("List-Unsubscribe", "<mailto:u@example.com?subject=stop>,\r\n\t<https://example.com/unsub/\r\n abc?a=1,2> (web), <http://example.com/plain>"),
        ("List-Unsubscribe-Post", " List-Unsubscribe=One-Click "),
    ]);
    assert_eq!(unsubscribe(&h), Some(json!({ "https": ["https://example.com/unsub/abc?a=1,2"], "mailto": ["mailto:u@example.com?subject=stop"], "one_click": true })));
    // Two headers are read as one list, each URI once.
    let h = headers(&[("List-Unsubscribe", "<https://a.example/u>"), ("List-Unsubscribe", "<https://a.example/u>, <mailto:x@a.example>")]);
    assert_eq!(unsubscribe(&h), Some(json!({ "https": ["https://a.example/u"], "mailto": ["mailto:x@a.example"], "one_click": false })));
}

#[test]
fn a_malformed_list_keeps_what_it_can_and_nothing_else() {
    // No brackets at all, as some senders write it.
    let h = headers(&[("List-Unsubscribe", "https://a.example/u, mailto:x@a.example")]);
    assert_eq!(unsubscribe(&h), Some(json!({ "https": ["https://a.example/u"], "mailto": ["mailto:x@a.example"], "one_click": false })));
    // An unclosed bracket runs to the end.
    let h = headers(&[("List-Unsubscribe", "<https://a.example/u>, <mailto:x@a.example")]);
    assert_eq!(unsubscribe(&h).unwrap()["mailto"], json!(["mailto:x@a.example"]));
    // Nothing usable: an empty bracket, a bare scheme, a mailto with no
    // address, another scheme, a URI too long to be real.
    let long = format!("<https://a.example/{}>", "x".repeat(MAX_URI_CHARS));
    for v in ["<>", "<https://>", "<mailto:>", "<ftp://a.example/u>", "garbage", "", long.as_str()] {
        assert_eq!(unsubscribe(&headers(&[("List-Unsubscribe", v)])), None, "{v}");
    }
    // Only so many of each kind.
    let many: Vec<String> = (0..10).map(|i| format!("<https://a.example/{i}>")).collect();
    let joined = many.join(",");
    let h = headers(&[("List-Unsubscribe", joined.as_str())]);
    assert_eq!(unsubscribe(&h).unwrap()["https"].as_array().unwrap().len(), MAX_URIS_PER_KIND);
}

#[test]
fn a_message_without_the_header_has_none() {
    assert_eq!(unsubscribe(&headers(&[("Subject", "hello"), ("List-Unsubscribe-Post", "List-Unsubscribe=One-Click")])), None);
    assert_eq!(unsubscribe(&json!(null)), None);
    assert_eq!(unsubscribe(&json!([])), None);
}
