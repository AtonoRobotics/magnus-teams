//! The `artifact` tool's actions (decisions/2026-12-03-one-tool-per-kind-of-work.md):
//! records the loop writes itself, as the rich-answer tools are, since an
//! artifact goes nowhere but to the people its chat was shared with. `edit` is `ui_edit`, which
//! changes an artifact or a named block of an answer by search and replace.
use super::store::Write;
use super::{outline, Kind, Wrote};
use crate::events::Ev;
use crate::kernel::{new_id, Kernel};
use crate::run::Flow;
use crate::state::Run;
use crate::tools::{obj, Label};
use crate::ui::docs;
use anyhow::Result;
use base64::Engine;
use magnus_adapter_proto::ToolSpec;
use serde_json::{json, Value};

pub const CREATE: &str = "artifact_create";
pub const READ: &str = "artifact_read";
pub const LIST: &str = "artifact_list";
pub const EXPORT: &str = "artifact_export";
/// The actions' tools, `ui_edit` (edit) among them: run records.
pub const ACTIONS: [&str; 5] = [CREATE, docs::EDIT_TOOL, READ, LIST, EXPORT];

const MADE: &str = "Make an artifact: a document the person keeps, opens and edits in the app, and can have as a PDF. text is Markdown with magnus-ui blocks, as an answer is; title defaults to its first heading.";
const EDITED: &str = "Change an artifact, or a named magnus-ui or magnus-html block of an answer, by search and replace: find must appear exactly once in it.";
const READS: &str = "An artifact's outline, its headings and named blocks with their sizes; with section, the text under that heading.";
const LISTS: &str = "The person's artifacts and those shared with them, the last changed first.";
const EXPORTS: &str = "Put an artifact in the person's files as a pdf, docx (Word) or md file.";

pub fn specs() -> Vec<ToolSpec> {
    let s = json!({ "type": "string" });
    let spec = |name: &str, description: &str, props: Value, required: &[&str]| ToolSpec { name: name.into(), description: description.into(), input_schema: obj(props, required) };
    vec![
        spec(CREATE, MADE, json!({ "title": s, "text": s }), &["text"]),
        spec(docs::EDIT_TOOL, EDITED, json!({ "id": s, "find": s, "replace": s }), &["id", "find", "replace"]),
        spec(READ, READS, json!({ "id": s, "section": s }), &["id"]),
        spec(LIST, LISTS, json!({}), &[]),
        spec(EXPORT, EXPORTS, json!({ "id": s, "format": { "type": "string", "enum": ["pdf", "docx", "md"] } }), &["id", "format"]),
    ]
}

/// What a call came to: its text, whether it failed, and what the app draws.
type Said = (String, bool, Option<Value>);

fn refused(why: impl std::fmt::Display) -> Said {
    (format!("Nothing was changed: {why}."), true, None)
}

/// A write's outcome, as the model and the app are told it.
fn said(w: Wrote) -> Said {
    match w {
        Wrote::Version { id, version, merged } => {
            let how = if merged { ", merged with changes made since" } else { "" };
            (format!("{id} is at version {version}{how}."), false, Some(json!({ "artifact": id, "version": version })))
        }
        Wrote::Conflicts { head, conflicts } => refused(format!("{} parts were changed since, and it is at version {head} now: read it again", conflicts.len())),
        Wrote::Refused(why) => refused(why),
        Wrote::Missing => refused("there is no such artifact"),
    }
}

/// What a run is shown of an artifact carries: what its writers had read,
/// and someone else's words when anyone else wrote part of it, as a
/// co-edited file's read does.
fn seen(a: &super::Artifact, person: &str) -> Label {
    let others = Label { untrusted: a.written_by_others(person), private: false };
    a.label.join(others)
}

fn s_id(input: &Value) -> &str {
    input["id"].as_str().unwrap_or_default()
}

/// The file name an artifact exports as.
pub(super) fn file_name(title: &str, ext: &str) -> String {
    let slug: String = title.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let slug = slug.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    format!("{}.{ext}", if slug.is_empty() { "artifact" } else { &slug })
}

impl Kernel {
    /// The loop's handling of the artifact actions, if `name` is one.
    pub(crate) async fn artifact_record(&self, run: &Run, call_id: &str, name: &str, input: &Value) -> Option<Result<Flow>> {
        let s = |k: &str| input[k].as_str().unwrap_or_default();
        let done = match name {
            CREATE => self.artifact_make(Write { person: &run.person, run: Some(run), title: input["title"].as_str(), text: s("text") }, Kind::Doc).await.map(said),
            docs::EDIT_TOOL => self.edit_called(run, s("id"), s("find"), s("replace")).await,
            READ => Ok(self.read_called(&run.person, s("id"), input["section"].as_str())),
            LIST => Ok(self.list_called(&run.person)),
            EXPORT => self.export_called(run, s("id"), s("format")).await,
            _ => return None,
        };
        // What the model is shown of an artifact carries what its writers
        // had read: a read of one a tainted run wrote taints this run too.
        let taint = match name {
            READ => self.read(|s| s.artifact(&run.person, s_id(input)).map(|a| (seen(a, &run.person), a.sources.iter().cloned().collect())).unwrap_or_default()),
            LIST => self.read(|s| {
                let all = s.artifacts_of(&run.person);
                (all.iter().fold(Label::PRINCIPAL, |l, a| l.join(seen(a, &run.person))), all.iter().flat_map(|a| a.sources.iter().cloned()).collect())
            }),
            _ => (Label::PRINCIPAL, vec![]),
        };
        Some(match done {
            Ok((text, is_error, data)) => self.result_labelled(&run.id, call_id, text, is_error, data, taint).await.map(|()| Flow::Continue),
            Err(e) => Err(e),
        })
    }

    async fn edit_called(&self, run: &Run, id: &str, find: &str, replace: &str) -> Result<Said> {
        let Some((head, text)) = self.read(|s| s.artifact(&run.person, id).map(|a| (a.version, a.text.clone()))) else {
            return Ok(self.block_edit(&run.person, id, find, replace));
        };
        Ok(match docs::edited(&text, find, replace) {
            Ok(new) => said(self.artifact_edit(id, head, Write { person: &run.person, run: Some(run), title: None, text: &new }).await?),
            Err(why) => refused(why),
        })
    }

    /// A named block of an answer, changed: what it makes must still draw,
    /// and clients get the result on the stream (`ui::docs::documents`).
    fn block_edit(&self, person: &str, id: &str, find: &str, replace: &str) -> Said {
        let Some(text) = self.read(|s| docs::documents(s, person).remove(id)) else { return refused(format!("there is no artifact or block {id:?}")) };
        let html = text.trim_start().starts_with('<');
        let new = docs::edited(&text, find, replace).and_then(|new| {
            let fence = docs::Fence { html, id: Some(id.to_string()), body: new.clone(), range: 0..0 };
            docs::problem(&fence, person, &[]).map_or(Ok(new), Err)
        });
        match new {
            Ok(new) => (format!("Edited {id}."), false, Some(json!({ "id": id, "text": new, "patch": { "find": find, "replace": replace } }))),
            Err(why) => refused(why),
        }
    }

    fn read_called(&self, person: &str, id: &str, section: Option<&str>) -> Said {
        let Some((title, version, text)) = self.read(|s| s.artifact(person, id).map(|a| (a.title.clone(), a.version, a.text.clone()))) else {
            return (format!("There is no artifact {id}."), true, None);
        };
        match section {
            Some(name) => match outline::section(&text, name) {
                Some(body) => (body.to_string(), false, None),
                None => (format!("{id} has no section {name:?}. Its outline:\n{}", outline::outline(&text)), true, None),
            },
            None => (format!("{title} ({id}, version {version}, {} chars)\n{}", text.len(), outline::outline(&text)), false, None),
        }
    }

    fn list_called(&self, person: &str) -> Said {
        let lines: Vec<String> = self.read(|s| s.artifacts_of(person).iter().map(|a| format!("{} · {} · version {}", a.id, a.title, a.version)).collect());
        (if lines.is_empty() { "The person has no artifacts.".into() } else { lines.join("\n") }, false, None)
    }

    async fn export_called(&self, run: &Run, id: &str, format: &str) -> Result<Said> {
        let Some((title, text)) = self.read(|s| s.artifact(&run.person, id).map(|a| (a.title.clone(), a.text.clone()))) else {
            return Ok((format!("There is no artifact {id}."), true, None));
        };
        let (bytes, media_type) = match format {
            "pdf" => match self.artifact_pdf(&run.id, &run.person, &text).await {
                Ok(pdf) => (pdf, "application/pdf"),
                Err(e) => return Ok((format!("The PDF could not be made: {e:#}."), true, None)),
            },
            "docx" => (super::ooxml::docx(&title, &text), super::ooxml::DOCX_TYPE),
            "md" => (text.into_bytes(), "text/markdown"),
            other => return Ok((format!("An artifact exports as pdf, docx or md, not {other:?}."), true, None)),
        };
        let (out, name, size) = (new_id("out"), file_name(&title, format), bytes.len());
        let data_b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        let output = crate::events::OutputPayload { id: out.clone(), run: run.id.clone(), name: name.clone(), media_type: media_type.into(), data_b64 };
        self.emit("kernel", Ev::Output(output)).await?;
        Ok((format!("Delivered {name} ({size} bytes) to the person."), false, Some(json!({ "output_id": out }))))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_export_is_named_from_its_title() {
        assert_eq!(super::file_name("Q3 review: Northwind!", "pdf"), "q3-review-northwind.pdf");
        assert_eq!(super::file_name("???", "md"), "artifact.md");
    }
}
