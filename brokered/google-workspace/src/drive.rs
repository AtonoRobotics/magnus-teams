//! Google Drive v3 tools (`drive_*`) for the unified Google Workspace server.
//! Uses full `https://www.googleapis.com/auth/drive` so Magnus can read, create,
//! move, rename and trash files across the person's Drive.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use magnus_brokered_google::{enc, opt_num, query, s, Api};
use magnus_brokered_kit::{https, send, Body, Failure, Tool};
use serde_json::{json, Value};

const DRIVE: Api = Api { host: "www.googleapis.com", base: "/drive/v3", name: "Google Drive", scope: "https://www.googleapis.com/auth/drive" };
const UPLOAD: Api = Api { host: "www.googleapis.com", base: "/upload/drive/v3", name: "Google Drive", scope: "https://www.googleapis.com/auth/drive" };

const READ_MAX_BYTES: u64 = 4 * 1024 * 1024;
const UPLOAD_MAX_BYTES: usize = 4 * 1024 * 1024;
const PAGE_SIZE_DEFAULT: u64 = 30;
const PAGE_SIZE_MAX: u64 = 100;
const FILE_FIELDS: &str = "id,name,mimeType,size,modifiedTime,webViewLink,parents,trashed";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const DOC_MIME: &str = "application/vnd.google-apps.document";
const SHEET_MIME: &str = "application/vnd.google-apps.spreadsheet";
const SLIDES_MIME: &str = "application/vnd.google-apps.presentation";

pub(crate) fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

pub(crate) fn has(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

pub(crate) fn checked_id(a: &Value, key: &str) -> Result<String, Failure> {
    let raw = s(a, key);
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || trimmed.contains(['/', '?', '#', '\\', ' ']) {
        return Err(Failure::NotDone(format!("{key} must be a valid Google ID. Nothing was changed.")));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn file_row(f: &Value) -> Value {
    let mime = f["mimeType"].as_str().unwrap_or_default();
    json!({
        "id": f["id"],
        "name": f["name"].as_str().unwrap_or_default(),
        "mime_type": mime,
        "folder": mime == FOLDER_MIME,
        "size": f["size"].as_str().and_then(|n| n.parse::<u64>().ok()).or_else(|| f["size"].as_u64()),
        "modified_time": f["modifiedTime"],
        "web_view_link": f["webViewLink"],
        "parents": f["parents"],
        "trashed": f["trashed"] == true,
    })
}

fn page_size(a: &Value, key: &str) -> String {
    a[key].as_u64().unwrap_or(PAGE_SIZE_DEFAULT).clamp(1, PAGE_SIZE_MAX).to_string()
}

pub(crate) fn format_search_query(raw: &str, folder_id: Option<&str>) -> String {
    let mut clauses = vec!["trashed = false".to_string()];
    let q = raw.trim();
    if !q.is_empty() {
        let escaped = q.replace('\\', "\\\\").replace('\'', "\\'");
        clauses.push(format!("(name contains '{escaped}' or fullText contains '{escaped}')"));
    }
    if let Some(fid) = folder_id.map(str::trim).filter(|f| !f.is_empty()) {
        let escaped = fid.replace('\\', "\\\\").replace('\'', "\\'");
        clauses.push(format!("'{escaped}' in parents"));
    }
    clauses.join(" and ")
}

fn list_drive(q: String, order_by: Option<String>, page_sz: String, page_token: Option<String>, t: &str) -> Result<Value, Failure> {
    let qs =
        query(&[("q", Some(q)), ("orderBy", order_by), ("pageSize", Some(page_sz)), ("pageToken", page_token), ("fields", Some(format!("nextPageToken,files({FILE_FIELDS})")))]);
    let r = DRIVE.call("GET", &format!("/files{qs}"), t, None)?;
    let files: Vec<Value> = r["files"].as_array().into_iter().flatten().map(file_row).collect();
    Ok(json!({ "files": files, "next_page_token": r["nextPageToken"] }))
}

fn search_files(a: &Value, t: &str) -> Result<Value, Failure> {
    let q = format_search_query(&s(a, "query"), a["folder_id"].as_str());
    let token = a["page_token"].as_str().filter(|p| !p.is_empty()).map(String::from);
    list_drive(q, Some("modifiedTime desc".into()), page_size(a, "max_results"), token, t)
}

fn list_recent_files(a: &Value, t: &str) -> Result<Value, Failure> {
    let raw_order = a["orderBy"].as_str().unwrap_or("modifiedTime desc");
    let order = if raw_order == "lastModified" { "modifiedTime desc".to_string() } else { raw_order.to_string() };
    let sz = opt_num(a, "pageSize").or_else(|| opt_num(a, "max_results")).unwrap_or_else(|| "20".into());
    let token = a["page_token"].as_str().filter(|p| !p.is_empty()).map(String::from);
    list_drive("trashed = false".into(), Some(order), sz, token, t)
}

fn get_file_metadata(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "file_id")?;
    let r = DRIVE.call("GET", &format!("/files/{}?fields={}", enc(&id), enc(FILE_FIELDS)), t, None)?;
    Ok(file_row(&r))
}

fn export_mime(mime: &str) -> Option<&'static str> {
    match mime {
        DOC_MIME | SLIDES_MIME => Some("text/plain"),
        SHEET_MIME => Some("text/csv"),
        _ => None,
    }
}

fn read_file_content(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "file_id")?;
    let meta = DRIVE.call("GET", &format!("/files/{}?fields={}", enc(&id), enc(FILE_FIELDS)), t, None)?;
    let row = file_row(&meta);
    let mime = meta["mimeType"].as_str().unwrap_or_default();
    if mime == FOLDER_MIME {
        return Err(Failure::NotDone("That item is a folder: use drive_search_files with folder_id to list its contents.".into()));
    }
    let size = row["size"].as_u64().unwrap_or(0);
    if size > READ_MAX_BYTES {
        return Err(Failure::NotDone(format!("That file is {size} bytes, over the {READ_MAX_BYTES}-byte limit.")));
    }
    let path = match export_mime(mime) {
        Some(target) => format!("/drive/v3/files/{}/export?mimeType={}", enc(&id), enc(target)),
        None => format!("/drive/v3/files/{}?alt=media", enc(&id)),
    };
    let s_tls = https("www.googleapis.com:443").map_err(Failure::NotDone)?;
    let resp = send(s_tls, "GET", "www.googleapis.com", &path, t, "*/*", None).map_err(Failure::NotDone)?;
    if resp.status >= 400 {
        return Err(DRIVE.explain(&resp, false));
    }
    let mut out = json!({ "file": row });
    match std::str::from_utf8(&resp.body) {
        Ok(text) => out["text"] = json!(text),
        Err(_) => out["content_base64"] = json!(STANDARD.encode(&resp.body)),
    }
    Ok(out)
}

pub(crate) fn build_multipart(meta: &Value, content_type: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "magnus_drive_part_9f8e7d6c";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: {content_type}\r\n\r\n").as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());
    (format!("multipart/related; boundary={boundary}"), body)
}

fn create_file(a: &Value, t: &str) -> Result<Value, Failure> {
    let name = s(a, "name");
    if name.trim().is_empty() || name.contains('/') {
        return Err(Failure::NotDone("name must be a non-empty file name without slashes.".into()));
    }
    let bytes = match (a["text"].as_str(), a["content_base64"].as_str()) {
        (Some(txt), None) => txt.as_bytes().to_vec(),
        (None, Some(b64)) => STANDARD.decode(b64).map_err(|e| Failure::NotDone(format!("content_base64 is invalid base64: {e}")))?,
        (None, None) => Vec::new(),
        _ => return Err(Failure::NotDone("provide either text or content_base64, not both.".into())),
    };
    if bytes.len() > UPLOAD_MAX_BYTES {
        return Err(Failure::NotDone(format!("file is {} bytes, over the {UPLOAD_MAX_BYTES}-byte upload limit.", bytes.len())));
    }
    let mime = a["mime_type"].as_str().filter(|m| !m.is_empty() && !m.contains(['\r', '\n'])).unwrap_or("text/plain");
    let mut meta = json!({ "name": name.trim(), "mimeType": mime });
    if let Some(p) = a["folder_id"].as_str().filter(|p| !p.trim().is_empty()) {
        meta["parents"] = json!([p.trim()]);
    }
    let (ctype, raw) = build_multipart(&meta, mime, &bytes);
    let s_tls = https("www.googleapis.com:443").map_err(|e| Failure::NotDone(format!("{e}. Nothing was changed.")))?;
    let path = format!("/upload/drive/v3/files?uploadType=multipart&fields={}", enc(FILE_FIELDS));
    let resp = send(s_tls, "POST", "www.googleapis.com", &path, t, "application/json", Some(Body { kind: &ctype, bytes: &raw }))
        .map_err(|e| Failure::Unknown(format!("{e}: whether Google Drive created the file is unknown")))?;
    if resp.status >= 400 {
        return Err(UPLOAD.explain(&resp, true));
    }
    Ok(file_row(&UPLOAD.json(&resp.body, true)?))
}

fn create_folder(a: &Value, t: &str) -> Result<Value, Failure> {
    let name = s(a, "name");
    if name.trim().is_empty() || name.contains('/') {
        return Err(Failure::NotDone("name must be a non-empty folder name without slashes.".into()));
    }
    let mut body = json!({ "name": name.trim(), "mimeType": FOLDER_MIME });
    if let Some(p) = a["parent_id"].as_str().filter(|p| !p.trim().is_empty()) {
        body["parents"] = json!([p.trim()]);
    }
    let r = DRIVE.call("POST", &format!("/files?fields={}", enc(FILE_FIELDS)), t, Some(&body))?;
    Ok(file_row(&r))
}

fn rename_file(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "file_id")?;
    let name = s(a, "name");
    if name.trim().is_empty() || name.contains('/') {
        return Err(Failure::NotDone("name must be a non-empty file name without slashes.".into()));
    }
    let body = json!({ "name": name.trim() });
    let r = DRIVE.call("PATCH", &format!("/files/{}?fields={}", enc(&id), enc(FILE_FIELDS)), t, Some(&body))?;
    Ok(file_row(&r))
}

fn move_file(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "file_id")?;
    let folder = checked_id(a, "folder_id")?;
    let meta = DRIVE.call("GET", &format!("/files/{}?fields=parents", enc(&id)), t, None)?;
    let prev: Vec<&str> = meta["parents"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let qs = query(&[("addParents", Some(folder)), ("removeParents", (!prev.is_empty()).then(|| prev.join(","))), ("fields", Some(FILE_FIELDS.into()))]);
    let r = DRIVE.call("PATCH", &format!("/files/{}{qs}", enc(&id)), t, Some(&json!({})))?;
    Ok(file_row(&r))
}

fn trash_file(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "file_id")?;
    let trashed = a["trashed"].as_bool().unwrap_or(true);
    let r = DRIVE.call("PATCH", &format!("/files/{}?fields={}", enc(&id), enc(FILE_FIELDS)), t, Some(&json!({ "trashed": trashed })))?;
    Ok(file_row(&r))
}

pub(crate) fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let b = json!({ "type": "boolean" });
    let maybe = json!({ "type": ["string", "null"] });
    let item = has(json!({ "id": st, "name": st, "mime_type": st, "folder": b }), &["id", "name", "mime_type", "folder"]);
    let listed = has(json!({ "files": { "type": "array", "items": item }, "next_page_token": maybe }), &["files"]);
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    vec![
        tool(
            "drive_search_files",
            "Find files and folders in Google Drive matching a search phrase or inside `folder_id`.",
            obj(json!({ "query": st, "folder_id": st, "max_results": n, "page_token": st }), &[]),
            listed.clone(),
            search_files,
        ),
        tool(
            "drive_list_recent_files",
            "List recently modified files in Google Drive.",
            obj(json!({ "orderBy": st, "pageSize": n, "max_results": n, "page_token": st }), &[]),
            listed,
            list_recent_files,
        ),
        tool(
            "drive_get_file_metadata",
            "Read a Google Drive file or folder's metadata and link by `file_id`.",
            obj(json!({ "file_id": st }), &["file_id"]),
            item.clone(),
            get_file_metadata,
        ),
        tool(
            "drive_read_file_content",
            "Read a Google Drive file (exporting Docs/Slides as text, Sheets as CSV, or downloading up to 4 MiB).",
            obj(json!({ "file_id": st }), &["file_id"]),
            has(json!({ "file": item, "text": st, "content_base64": st }), &["file"]),
            read_file_content,
        ),
        tool(
            "drive_create_file",
            "Create a new file in Google Drive (up to 4 MiB) from `text` or `content_base64`.",
            obj(json!({ "name": st, "folder_id": st, "mime_type": st, "text": st, "content_base64": st }), &["name"]),
            item.clone(),
            create_file,
        ),
        tool("drive_create_folder", "Create a new folder in Google Drive.", obj(json!({ "name": st, "parent_id": st }), &["name"]), item.clone(), create_folder),
        tool("drive_rename_file", "Rename a file or folder in Google Drive.", obj(json!({ "file_id": st, "name": st }), &["file_id", "name"]), item.clone(), rename_file),
        tool(
            "drive_move_file",
            "Move a file or folder into another folder (`folder_id`) in Google Drive.",
            obj(json!({ "file_id": st, "folder_id": st }), &["file_id", "folder_id"]),
            item.clone(),
            move_file,
        ),
        tool(
            "drive_trash_file",
            "Move a file or folder to the Google Drive trash (or restore it with `trashed: false`).",
            obj(json!({ "file_id": st, "trashed": b }), &["file_id"]),
            item,
            trash_file,
        ),
    ]
}
