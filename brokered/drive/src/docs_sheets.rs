//! Structured Google Docs (`docs.googleapis.com/v1`) and Google Sheets
//! (`sheets.googleapis.com/v4`) tools for `magnus-drive`.

use crate::{checked_id, has, obj};
use magnus_brokered_google::{enc, s, Api};
use magnus_brokered_kit::{Failure, Tool};
use serde_json::{json, Value};

const DOCS: Api = Api { host: "docs.googleapis.com", base: "/v1", name: "Google Docs", scope: "https://www.googleapis.com/auth/drive.file" };
const SHEETS: Api = Api { host: "sheets.googleapis.com", base: "/v4", name: "Google Sheets", scope: "https://www.googleapis.com/auth/drive.file" };

/// Extract plain text from a Google Docs v1 `Document` JSON payload
/// (paragraphs and table cells, in reading order).
pub(crate) fn extract_doc_text(doc: &Value) -> String {
    let mut out = String::new();
    if let Some(items) = doc["body"]["content"].as_array() {
        collect_elements(items, &mut out);
    }
    out
}

fn collect_elements(elements: &[Value], out: &mut String) {
    for el in elements {
        if let Some(elems) = el["paragraph"]["elements"].as_array() {
            for run in elems {
                if let Some(txt) = run["textRun"]["content"].as_str() {
                    out.push_str(txt);
                }
            }
        } else if let Some(rows) = el["table"]["tableRows"].as_array() {
            for row in rows {
                let mut cells = Vec::new();
                if let Some(tcells) = row["tableCells"].as_array() {
                    for cell in tcells {
                        let mut cell_txt = String::new();
                        if let Some(content) = cell["content"].as_array() {
                            collect_elements(content, &mut cell_txt);
                        }
                        cells.push(cell_txt.trim().replace('\n', " "));
                    }
                }
                if !cells.is_empty() {
                    out.push_str(&cells.join("\t"));
                    out.push('\n');
                }
            }
        }
    }
}

fn read_document(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "document_id")?;
    let doc = DOCS.call("GET", &format!("/documents/{}", enc(&id)), t, None)?;
    Ok(json!({
        "document_id": doc["documentId"].as_str().unwrap_or(&id),
        "title": doc["title"].as_str().unwrap_or_default(),
        "revision_id": doc["revisionId"],
        "text": extract_doc_text(&doc),
    }))
}

fn append_document_text(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "document_id")?;
    let text = s(a, "text");
    if text.is_empty() {
        return Err(Failure::NotDone("text to append must not be empty.".into()));
    }
    let body = json!({
        "requests": [{
            "insertText": {
                "endOfSegmentLocation": { "segmentId": "" },
                "text": text,
            }
        }]
    });
    let r = DOCS.call("POST", &format!("/documents/{}:batchUpdate", enc(&id)), t, Some(&body))?;
    Ok(json!({
        "document_id": r["documentId"].as_str().unwrap_or(&id),
        "appended_chars": text.chars().count(),
    }))
}

fn checked_range(a: &Value) -> Result<String, Failure> {
    let r = s(a, "range");
    let trimmed = r.trim();
    if trimmed.is_empty() || trimmed.len() > 200 {
        return Err(Failure::NotDone("range is required (for example Sheet1!A1:D20).".into()));
    }
    Ok(trimmed.to_string())
}

fn read_sheet_values(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "spreadsheet_id")?;
    let range = checked_range(a)?;
    let r = SHEETS.call("GET", &format!("/spreadsheets/{}/values/{}", enc(&id), enc(&range)), t, None)?;
    let values = r["values"].as_array().cloned().unwrap_or_default();
    Ok(json!({
        "spreadsheet_id": id,
        "range": r["range"].as_str().unwrap_or(&range),
        "values": values,
    }))
}

pub(crate) fn checked_rows(a: &Value) -> Result<Vec<Vec<Value>>, Failure> {
    let rows = a["values"].as_array().ok_or_else(|| Failure::NotDone("values must be a 2D array of rows.".into()))?;
    if rows.is_empty() {
        return Err(Failure::NotDone("values must include at least one row.".into()));
    }
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let cells = r.as_array().ok_or_else(|| Failure::NotDone("each entry in values must be an array of cell values.".into()))?;
        out.push(cells.clone());
    }
    Ok(out)
}

fn append_sheet_rows(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "spreadsheet_id")?;
    let range = checked_range(a)?;
    let rows = checked_rows(a)?;
    let body = json!({ "majorDimension": "ROWS", "values": rows });
    let path = format!("/spreadsheets/{}/values/{}:append?valueInputOption=USER_ENTERED&insertDataOption=INSERT_ROWS", enc(&id), enc(&range));
    let r = SHEETS.call("POST", &path, t, Some(&body))?;
    Ok(json!({
        "spreadsheet_id": r["spreadsheetId"].as_str().unwrap_or(&id),
        "updated_range": r["updates"]["updatedRange"].as_str().unwrap_or(&range),
        "updated_rows": r["updates"]["updatedRows"].as_u64().unwrap_or(rows.len() as u64),
    }))
}

fn update_sheet_values(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "spreadsheet_id")?;
    let range = checked_range(a)?;
    let rows = checked_rows(a)?;
    let body = json!({ "majorDimension": "ROWS", "values": rows });
    let path = format!("/spreadsheets/{}/values/{}?valueInputOption=USER_ENTERED", enc(&id), enc(&range));
    let r = SHEETS.call("PUT", &path, t, Some(&body))?;
    Ok(json!({
        "spreadsheet_id": r["spreadsheetId"].as_str().unwrap_or(&id),
        "updated_range": r["updatedRange"].as_str().unwrap_or(&range),
        "updated_cells": r["updatedCells"].as_u64().unwrap_or(0),
    }))
}

pub(crate) fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let rows = json!({ "type": "array", "items": { "type": "array" } });
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    vec![
        tool(
            "read_document",
            "Read a Google Doc's title and structured body text (paragraphs and tables) by `document_id`.",
            obj(json!({ "document_id": st }), &["document_id"]),
            has(json!({ "document_id": st, "title": st, "text": st }), &["document_id", "title", "text"]),
            read_document,
        ),
        tool(
            "append_document_text",
            "Append text to the end of a Google Doc Magnus created (`drive.file`).",
            obj(json!({ "document_id": st, "text": st }), &["document_id", "text"]),
            has(json!({ "document_id": st, "appended_chars": n }), &["document_id", "appended_chars"]),
            append_document_text,
        ),
        tool(
            "read_sheet_values",
            "Read cell values from a Google Sheet range (such as `Sheet1!A1:F50`).",
            obj(json!({ "spreadsheet_id": st, "range": st }), &["spreadsheet_id", "range"]),
            has(json!({ "spreadsheet_id": st, "range": st, "values": rows }), &["spreadsheet_id", "range", "values"]),
            read_sheet_values,
        ),
        tool(
            "append_sheet_rows",
            "Append rows to a table range in a Google Sheet Magnus created (`drive.file`).",
            obj(json!({ "spreadsheet_id": st, "range": st, "values": rows }), &["spreadsheet_id", "range", "values"]),
            has(json!({ "spreadsheet_id": st, "updated_range": st, "updated_rows": n }), &["spreadsheet_id", "updated_range", "updated_rows"]),
            append_sheet_rows,
        ),
        tool(
            "update_sheet_values",
            "Write cell values into a specific range of a Google Sheet Magnus created (`drive.file`).",
            obj(json!({ "spreadsheet_id": st, "range": st, "values": rows }), &["spreadsheet_id", "range", "values"]),
            has(json!({ "spreadsheet_id": st, "updated_range": st, "updated_cells": n }), &["spreadsheet_id", "updated_range", "updated_cells"]),
            update_sheet_values,
        ),
    ]
}
