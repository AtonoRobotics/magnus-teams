//! Pictures in a file Magnus writes: a document's images (`word::Block::Image`),
//! a slide's picture and picture shapes (`slides::Slide`). Magnus names a
//! picture rather than sending its bytes: an image it made with
//! `image_generate`, by the id that gave it, or one already in the file, as
//! `media:N` (the Nth picture), which is how `artifact_read` shows them. Each
//! becomes the data URL the file keeps. A picture still being made is waited
//! for.
use super::ooxml::media;
use crate::kernel::Kernel;
use crate::ui::images::made_for;
use serde_json::Value;
use std::time::Duration;

/// How long a document waits for a picture still being made: longer than
/// a picture is given (`ui::images`).
const PICTURE_WAIT: Duration = Duration::from_secs(200);
const PICTURE_POLL: Duration = Duration::from_millis(500);
/// How Magnus names a picture already in the file.
const IN_FILE: &str = "media:";
/// The fields a picture is in: an image's or a shape's `src`, a slide's `picture`.
const PICTURE_FIELDS: [&str; 2] = ["src", "picture"];

/// Each picture field of the content that holds something, in order.
fn pictures(content: &mut Value) -> Vec<&mut Value> {
    let mut out = vec![];
    fn walk<'a>(v: &'a mut Value, out: &mut Vec<&'a mut Value>) {
        match v {
            Value::Object(o) => {
                for (k, x) in o.iter_mut() {
                    if PICTURE_FIELDS.contains(&k.as_str()) && x.as_str().is_some_and(|s| !s.is_empty()) {
                        out.push(x);
                    } else {
                        walk(x, out);
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    walk(content, &mut out);
    out
}

/// Content as Magnus is shown it: each picture as `media:N`, not its bytes.
pub(super) fn named(mut content: Value) -> Value {
    for (n, p) in pictures(&mut content).into_iter().enumerate() {
        *p = Value::String(format!("{IN_FILE}{}", n + 1));
    }
    content
}

/// The pictures of content as it is kept.
pub(super) fn kept(content: Option<&Value>) -> Vec<String> {
    let mut c = content.cloned().unwrap_or_default();
    pictures(&mut c).into_iter().filter_map(|p| p.as_str().map(String::from)).collect()
}

/// Content with each `media:N` the picture it names in `had`.
pub(super) fn restored(mut content: Value, had: &[String]) -> Result<Value, String> {
    for p in pictures(&mut content) {
        let name = p.as_str().unwrap_or_default().trim().to_string();
        if let Some(n) = name.strip_prefix(IN_FILE) {
            *p = Value::String(n.parse::<usize>().ok().and_then(|n| had.get(n.wrapping_sub(1))).cloned().ok_or(format!("the file has no picture {name}"))?);
        }
    }
    Ok(content)
}

impl Kernel {
    /// Content with each picture Magnus named as the data URL the file
    /// keeps: Err says which cannot be had. `before` is the parts of the
    /// version it is made on, whose pictures `media:N` names.
    pub(super) async fn with_pictures(&self, person: &str, content: Value, before: Option<&Value>) -> Result<Value, String> {
        let mut content = restored(content, &kept(before))?;
        for p in pictures(&mut content) {
            let name = p.as_str().unwrap_or_default().trim().to_string();
            if !name.starts_with("data:") {
                *p = Value::String(self.made_picture(person, &name).await?);
            }
        }
        Ok(content)
    }

    /// A picture `image_generate` made for the person, once it is made.
    async fn made_picture(&self, person: &str, id: &str) -> Result<String, String> {
        if id.is_empty() {
            return Err("an image's src names a picture: an image_generate id, or media:N for one already in the file".into());
        }
        let until = tokio::time::Instant::now() + PICTURE_WAIT;
        loop {
            if let Some(png) = made_for(self, person, id)? {
                return media::data_url(&png).ok_or(format!("the image {id} is not a PNG"));
            }
            if tokio::time::Instant::now() >= until {
                return Err(format!("the image {id} is still being made"));
            }
            tokio::time::sleep(PICTURE_POLL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn magnus_sees_pictures_by_name_not_bytes() {
        let content = json!({ "blocks": [{ "type": "para", "runs": [] }, { "type": "image", "src": "data:image/png;base64,AAAA" }, { "type": "image", "src": "data:image/png;base64,BBBB", "caption": "Lake" }] });
        let shown = named(content);
        assert_eq!(shown["blocks"][1]["src"], "media:1");
        assert_eq!(shown["blocks"][2]["src"], "media:2");
        assert_eq!(shown["blocks"][2]["caption"], "Lake");
    }

    #[test]
    fn a_slides_pictures_are_named_and_put_back() {
        let content = json!({ "slides": [{ "layout": "cover", "picture": "data:image/png;base64,AAAA", "shapes": [{ "kind": "picture", "src": "data:image/png;base64,BBBB" }, { "kind": "text" }] }] });
        let shown = named(content.clone());
        assert_eq!(shown["slides"][0]["picture"], "media:1");
        assert_eq!(shown["slides"][0]["shapes"][0]["src"], "media:2");
        assert_eq!(restored(shown, &kept(Some(&content))).unwrap(), content);
        assert!(restored(json!({ "slides": [{ "picture": "media:3" }] }), &kept(Some(&content))).is_err());
    }
}
