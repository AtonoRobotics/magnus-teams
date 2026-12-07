//! The `artifact` tool's actions (decisions/2026-12-03-one-tool-per-kind-of-work.md):
//! records the loop writes itself, as the rich-answer tools are, since an
//! artifact goes nowhere but to the people its chat was shared with. An
//! artifact is a file Magnus builds in its computer, the way that file is
//! made, and keeps (decisions/2026-12-06-artifacts-are-made-as-files.md):
//! `create` keeps it, `open` puts its current version back in the computer,
//! `update` keeps the changed file as the next version. `edit` is `ui_edit`,
//! which changes a named block of an answer by search and replace.
use super::store::Write;
use super::{outline, Body, Format, Kind, Wrote};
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
pub const OPEN: &str = "artifact_open";
pub const UPDATE: &str = "artifact_update";
pub const READ: &str = "artifact_read";
pub const LIST: &str = "artifact_list";
pub const EXPORT: &str = "artifact_export";
/// The actions' tools, `ui_edit` (edit) among them: run records.
pub const ACTIONS: [&str; 7] = [CREATE, OPEN, UPDATE, docs::EDIT_TOOL, READ, LIST, EXPORT];

const MADE: &str = "Keep a file you made in your computer as an artifact, which the person opens, edits and downloads in the app, version by version: a Word document (.docx), spreadsheet (.xlsx), presentation (.pptx), PDF (.pdf), web page (.html), drawing (.svg), image (.png, .jpg), CSV table (.csv) or Markdown file (.md). Build it as that file is built, for example with python-docx, openpyxl, python-pptx or reportlab, LibreOffice, or the page or drawing written out; Markdown only for a Markdown file. path is the file, its kind from its extension; from: computer or sandbox, left out it is looked for where you have been working. title names it; left out, its file name does.";
const OPENS: &str = "Put an artifact's current version, with any changes the person made in the app, in your sandbox as its file, to change it there: at path, else under /workspace/ by its name. Keep the changed file with artifact_update.";
const UPDATED: &str = "Keep a changed file as an artifact's next version. path is the file; version is the one you opened, and changes made since are merged into a Word document, spreadsheet or presentation; any other file is replaced whole. from as for artifact_create.";
const EDITED: &str = "Change a named magnus-ui or magnus-html block of an answer by search and replace: find must appear exactly once in it.";
const READS: &str =
    "An artifact's outline, its headings and named blocks with their sizes; with section, the text under that heading. A PDF or image has no text here: open it to look at it.";
const LISTS: &str = "The person's artifacts and those shared with them, the last changed first.";
const EXPORTS: &str = "Put a copy of an artifact's file in the person's files.";

pub fn specs() -> Vec<ToolSpec> {
    let s = json!({ "type": "string" });
    let from = json!({ "type": "string", "enum": ["computer", "sandbox"] });
    let spec = |name: &str, description: &str, props: Value, required: &[&str]| ToolSpec { name: name.into(), description: description.into(), input_schema: obj(props, required) };
    vec![
        spec(CREATE, MADE, json!({ "path": s, "title": s, "from": from }), &["path"]),
        spec(OPEN, OPENS, json!({ "id": s, "path": s }), &["id"]),
        spec(UPDATE, UPDATED, json!({ "id": s, "path": s, "version": { "type": "integer" }, "from": from }), &["id", "path"]),
        spec(docs::EDIT_TOOL, EDITED, json!({ "id": s, "find": s, "replace": s }), &["id", "find", "replace"]),
        spec(READ, READS, json!({ "id": s, "section": s }), &["id"]),
        spec(LIST, LISTS, json!({}), &[]),
        spec(EXPORT, EXPORTS, json!({ "id": s }), &["id"]),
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

/// A title from a file's name: its name without the extension, words apart.
fn title_of_path(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    stem.replace(['_', '-'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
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
            CREATE => self.create_called(run, input).await,
            OPEN => self.open_called(run, s("id"), input["path"].as_str()).await,
            UPDATE => self.update_called(run, input).await,
            docs::EDIT_TOOL => Ok(self.block_edit(&run.person, s("id"), s("find"), s("replace"))),
            READ => Ok(self.read_called(&run.person, s("id"), input["section"].as_str())),
            LIST => Ok(self.list_called(&run.person)),
            EXPORT => self.export_called(run, s("id")).await,
            _ => return None,
        };
        // What the model is shown of an artifact carries what its writers
        // had read: a read of one a tainted run wrote taints this run too.
        let taint = match name {
            READ | OPEN => self.read(|s| s.artifact(&run.person, s_id(input)).map(|a| (seen(a, &run.person), a.sources.iter().cloned().collect())).unwrap_or_default()),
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

    /// The file a call names, read from where Magnus made it, as the
    /// artifact it is; Err says why not.
    async fn file_called(&self, run: &Run, input: &Value) -> Result<std::result::Result<Body, String>> {
        let path = input["path"].as_str().unwrap_or_default().trim();
        let Some(format) = Format::of_path(path) else {
            let kinds: Vec<&str> = Format::ALL.iter().map(|f| f.ext()).collect();
            return Ok(Err(format!("{path:?} is not a kind of file an artifact is; its name ends in one of .{}", kinds.join(", ."))));
        };
        Ok(match self.delivered_bytes(&run.id, path, input).await? {
            Some((bytes, _)) => Ok(Body::of_file(format, bytes)),
            None => Err(format!("{path} is in neither your computer nor your sandbox")),
        })
    }

    async fn create_called(&self, run: &Run, input: &Value) -> Result<Said> {
        let body = match self.file_called(run, input).await? {
            Ok(b) => b,
            Err(why) => return Ok(refused(why)),
        };
        let title = input["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).map_or_else(|| title_of_path(input["path"].as_str().unwrap_or_default()), String::from);
        Ok(said(self.artifact_make(Write { person: &run.person, run: Some(run), title: Some(&title), body }, Kind::Doc).await?))
    }

    async fn open_called(&self, run: &Run, id: &str, path: Option<&str>) -> Result<Said> {
        let Some((title, version, body)) = self.read(|s| s.artifact(&run.person, id).map(|a| (a.title.clone(), a.version, a.body.clone()))) else {
            return Ok((format!("There is no artifact {id}."), true, None));
        };
        let path = path.map(str::trim).filter(|p| !p.is_empty()).map_or_else(|| format!("/workspace/{}", file_name(&title, body.format().ext())), String::from);
        Ok(match self.sandboxes.write(&run.id, &path, body.bytes()).await {
            Ok(v) if v["error"].is_null() => (format!("{title} ({id}), version {version}, a {}, is at {path} in your sandbox.", body.format().name()), false, None),
            Ok(v) => (format!("{id} could not be put at {path}: {}.", v["error"]), true, None),
            Err(e) => (format!("{id} could not be put in your sandbox: {e:#}."), true, None),
        })
    }

    async fn update_called(&self, run: &Run, input: &Value) -> Result<Said> {
        let id = s_id(input);
        let Some(head) = self.read(|s| s.artifact(&run.person, id).map(|a| a.version)) else {
            return Ok((format!("There is no artifact {id}."), true, None));
        };
        let body = match self.file_called(run, input).await? {
            Ok(b) => b,
            Err(why) => return Ok(refused(why)),
        };
        let base = input["version"].as_u64().and_then(|v| u32::try_from(v).ok()).unwrap_or(head);
        Ok(said(self.artifact_edit(id, base, Write { person: &run.person, run: Some(run), title: None, body }).await?))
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
        let Some((title, version, text, format)) = self.read(|s| s.artifact(person, id).map(|a| (a.title.clone(), a.version, a.body.markup(), a.format))) else {
            return (format!("There is no artifact {id}."), true, None);
        };
        match section {
            Some(name) => match outline::section(&text, name) {
                Some(body) => (body.to_string(), false, None),
                None => (format!("{id} has no section {name:?}. Its outline:\n{}", outline::outline(&text)), true, None),
            },
            None => (format!("{title} ({id}, a {} file, version {version}, {} chars)\n{}", format.ext(), text.len(), outline::outline(&text)), false, None),
        }
    }

    fn list_called(&self, person: &str) -> Said {
        let lines: Vec<String> =
            self.read(|s| s.artifacts_of(person).iter().map(|a| format!("{} · {} · {} file · version {}", a.id, a.title, a.format.ext(), a.version)).collect());
        (if lines.is_empty() { "The person has no artifacts.".into() } else { lines.join("\n") }, false, None)
    }

    async fn export_called(&self, run: &Run, id: &str) -> Result<Said> {
        let Some((title, body)) = self.read(|s| s.artifact(&run.person, id).map(|a| (a.title.clone(), a.body.clone()))) else {
            return Ok((format!("There is no artifact {id}."), true, None));
        };
        let format = body.format();
        let (out, name, size) = (new_id("out"), file_name(&title, format.ext()), body.bytes().len());
        let data_b64 = base64::engine::general_purpose::STANDARD.encode(body.bytes());
        let output = crate::events::OutputPayload { id: out.clone(), run: run.id.clone(), name: name.clone(), media_type: format.media_type().into(), data_b64 };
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
        assert_eq!(super::title_of_path("/workspace/q3_pilot-budget.xlsx"), "q3 pilot budget");
    }
}
