//! Pictures in a document Magnus writes (`ooxml::word::Block::Image`).
//! Magnus names a picture rather than sending its bytes: an image it made
//! with `image_generate`, by the id that gave it, or one already in the
//! document, as `media:N` (the Nth picture), which is how `artifact_read`
//! shows them. Each becomes the data URL the document keeps. A picture still
//! being made is waited for.
use super::ooxml::media;
use super::ooxml::word::{Block, Word};
use crate::kernel::Kernel;
use crate::ui::images::made_for;
use serde_json::Value;
use std::time::Duration;

/// How long a document waits for a picture still being made: longer than
/// a picture is given (`ui::images`).
const PICTURE_WAIT: Duration = Duration::from_secs(200);
const PICTURE_POLL: Duration = Duration::from_millis(500);
/// How Magnus names a picture already in the document.
const IN_DOCUMENT: &str = "media:";

/// The pictures of a document's content, in order: each block that is one.
fn pictures(content: &mut Value) -> impl Iterator<Item = &mut Value> {
    content.get_mut("blocks").and_then(Value::as_array_mut).into_iter().flatten().filter(|b| b["type"] == "image")
}

/// Content as Magnus is shown it: each picture as `media:N`, not its bytes.
pub(super) fn named(mut content: Value) -> Value {
    for (n, b) in pictures(&mut content).enumerate() {
        b["src"] = Value::String(format!("{IN_DOCUMENT}{}", n + 1));
    }
    content
}

/// The pictures of a document as they are kept.
fn kept(before: Option<&Word>) -> Vec<String> {
    before.map_or(vec![], |w| w.blocks.iter().filter_map(|b| if let Block::Image { src, .. } = b { Some(src.clone()) } else { None }).collect())
}

impl Kernel {
    /// Content with each picture Magnus named as the data URL the document
    /// keeps: Err says which cannot be had. `before` is the version it is
    /// made on, whose pictures `media:N` names.
    pub(super) async fn with_pictures(&self, person: &str, mut content: Value, before: Option<&Word>) -> Result<Value, String> {
        let had = kept(before);
        for b in pictures(&mut content) {
            let name = b["src"].as_str().unwrap_or_default().trim().to_string();
            if name.starts_with("data:") {
                continue;
            }
            let url = match name.strip_prefix(IN_DOCUMENT) {
                Some(n) => n.parse::<usize>().ok().and_then(|n| had.get(n.wrapping_sub(1))).cloned().ok_or(format!("the document has no picture {name}"))?,
                None => self.made_picture(person, &name).await?,
            };
            b["src"] = Value::String(url);
        }
        Ok(content)
    }

    /// A picture `image_generate` made for the person, once it is made.
    async fn made_picture(&self, person: &str, id: &str) -> Result<String, String> {
        if id.is_empty() {
            return Err("an image's src names a picture: an image_generate id, or media:N for one already in the document".into());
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
}
