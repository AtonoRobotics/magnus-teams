//! The `artifact` tool's actions (decisions/2026-12-03-one-tool-per-kind-of-work.md):
//! records the loop writes itself, as the rich-answer tools are, since an
//! artifact goes nowhere but to the people its chat was shared with. `edit` is `ui_edit`, which
//! changes an artifact or a named block of an answer by search and replace.
use super::ooxml::{self, markup, word::Block, Parts, Word};
use super::store::{title_of, Write};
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
pub const READ: &str = "artifact_read";
pub const LIST: &str = "artifact_list";
pub const EXPORT: &str = "artifact_export";
/// The actions' tools, `ui_edit` (edit) among them: run records.
pub const ACTIONS: [&str; 5] = [CREATE, docs::EDIT_TOOL, READ, LIST, EXPORT];

const MADE: &str = "Make an artifact: a file the person keeps, opens and edits in the app. format is the file asked for: docx, a Word document (the default for a document); xlsx, a spreadsheet; pptx, a presentation; or md, a Markdown file. text is its content in markup, built into that file once; from then on the artifact is the file. A Word document or Markdown file is written as an answer is, Markdown marks with magnus-ui blocks for charts and data. A spreadsheet is, for each sheet, a `## sheet name` line over a Markdown table whose first row is the header; a cell starting with = is an Excel formula. A presentation is its slides apart by --- lines, each a `# title` line then a `## subtitle`, `- item` lines, a `> quote`, a table or plain text. title defaults to its first heading.";
const EDITED: &str = "Change an artifact, or a named magnus-ui or magnus-html block of an answer, by search and replace: find must appear exactly once in it. A Word document, spreadsheet or presentation is searched as read shows it, and the change is written into its file.";
const READS: &str = "An artifact's outline, its headings and named blocks with their sizes; with section, the text under that heading.";
const LISTS: &str = "The person's artifacts and those shared with them, the last changed first.";
const EXPORTS: &str = "Put a copy of an artifact in the person's files: as its own file (docx, xlsx, pptx or md), as md, or as a pdf.";

pub fn specs() -> Vec<ToolSpec> {
    let s = json!({ "type": "string" });
    let spec = |name: &str, description: &str, props: Value, required: &[&str]| ToolSpec { name: name.into(), description: description.into(), input_schema: obj(props, required) };
    vec![
        spec(CREATE, MADE, json!({ "title": s, "text": s, "format": { "type": "string", "enum": ["pdf", "docx", "xlsx", "pptx", "md"] } }), &["text"]),
        spec(docs::EDIT_TOOL, EDITED, json!({ "id": s, "find": s, "replace": s }), &["id", "find", "replace"]),
        spec(READ, READS, json!({ "id": s, "section": s }), &["id"]),
        spec(LIST, LISTS, json!({}), &[]),
        spec(EXPORT, EXPORTS, json!({ "id": s, "format": { "type": "string", "enum": ["pdf", "docx", "xlsx", "pptx", "md"] } }), &["id", "format"]),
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

/// Content as Magnus wrote it, as the file asked for: a Markdown file's
/// text, or the Office file built from its markup. What does not draw, and a
/// spreadsheet or presentation with nothing in it, is refused.
pub(super) fn made(person: &str, title: Option<&str>, text: &str, format: &str) -> Result<Body, String> {
    let format = match format {
        "" => Format::Docx,
        f => Format::of_ext(f).ok_or_else(|| format!("an artifact is a docx, xlsx, pptx or md file, not {f:?}"))?,
    };
    if format == Format::Md {
        return Ok(Body::Md(text.to_string()));
    }
    if format == Format::Docx {
        if docs::fences(text).iter().any(|f| f.html) {
            return Err("a Word document's blocks are magnus-ui; magnus-html stays in answers".into());
        }
        if let Some(why) = docs::problems(text, person, &[]) {
            return Err(why);
        }
    }
    let title = title.map(str::trim).filter(|t| !t.is_empty()).map_or_else(|| title_of(text), String::from);
    let parts = Parts::of_markup(format, &title, text).ok_or("that is not an Office file's markup")?;
    if parts.is_empty() && format != Format::Docx {
        return Err(match format {
            Format::Xlsx => "a spreadsheet's text is a `## sheet name` line over a Markdown table, and no table was found".into(),
            _ => "a presentation's text is its slides, each starting with a `# title` line, and none was found".into(),
        });
    }
    Ok(Body::of_parts(&title, &parts))
}

/// A Word document changed by search and replace in its markup (what
/// `artifact_read` shows): `find` must appear once. Its charts, drawn as
/// `[chart]` there, are kept as they were.
fn word_edited(w: &Word, find: &str, replace: &str) -> Result<Word, String> {
    let text = markup::markup_of(w);
    let new = docs::edited(&text, find, replace)?;
    let mut charts = w.blocks.iter().filter(|b| matches!(b, Block::Chart { .. })).cloned();
    let mut out = markup::word_of(&new);
    for b in &mut out.blocks {
        if matches!(b, Block::Para { runs } if runs.len() == 1 && runs[0].text == "[chart]" && runs[0].link.is_none()) {
            match charts.next() {
                Some(c) => *b = c,
                None => return Err("a chart is made with a magnus-ui block, not by writing [chart]".into()),
            }
        }
    }
    Ok(out)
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
            CREATE => match made(&run.person, input["title"].as_str(), s("text"), s("format")) {
                Ok(body) => self.artifact_make(Write { person: &run.person, run: Some(run), title: input["title"].as_str(), body }, Kind::Doc).await.map(said),
                Err(why) => Ok(refused(why)),
            },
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
        let Some((head, body, title)) = self.read(|s| s.artifact(&run.person, id).map(|a| (a.version, a.body.clone(), a.title.clone()))) else {
            return Ok(self.block_edit(&run.person, id, find, replace));
        };
        let new = match &body {
            Body::Md(text) => docs::edited(text, find, replace).map(Body::Md),
            Body::Office(..) => match body.parts() {
                Some(Parts::Word(w)) => word_edited(&w, find, replace).map(Parts::Word),
                Some(p) => {
                    docs::edited(&p.markup(), find, replace).and_then(|new| Parts::of_markup(p.format(), &title, &new).ok_or_else(|| "its markup does not read back".into()))
                }
                None => Err("its file could not be read".into()),
            }
            .map(|p| Body::of_parts(&title, &p)),
        };
        Ok(match new {
            Ok(body) => said(self.artifact_edit(id, head, Write { person: &run.person, run: Some(run), title: None, body }).await?),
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

    async fn export_called(&self, run: &Run, id: &str, format: &str) -> Result<Said> {
        let Some((title, body)) = self.read(|s| s.artifact(&run.person, id).map(|a| (a.title.clone(), a.body.clone()))) else {
            return Ok((format!("There is no artifact {id}."), true, None));
        };
        let own = body.format();
        let (bytes, media_type) = match format {
            "pdf" => {
                let made = match body.parts() {
                    Some(Parts::Slides(d)) => Ok(crate::ui::deck::pdf(&serde_json::to_value(&d).unwrap_or_default())),
                    _ => self.artifact_pdf(&run.id, &run.person, &body.markup()).await,
                };
                match made {
                    Ok(pdf) => (pdf, "application/pdf"),
                    Err(e) => return Ok((format!("The PDF could not be made: {e:#}."), true, None)),
                }
            }
            "md" => (body.markup().into_bytes(), Format::Md.media_type()),
            f if Format::of_ext(f) == Some(own) => (body.bytes().to_vec(), own.media_type()),
            "docx" if own == Format::Md => (ooxml::docx(&title, &markup::word_of(&body.markup())), ooxml::DOCX_TYPE),
            other => return Ok((format!("{title} is a {}: it exports as {}, md or pdf, not {other:?}.", own.name(), own.ext()), true, None)),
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
