//! Additional Outlook mail tools (`outlook_get_attachment`, `outlook_forward_draft`,
//! `outlook_delete_draft`, `outlook_list_folders`, `outlook_create_folder`,
//! `outlook_mark_read`) — all covered by existing `Mail.ReadWrite`.

use magnus_brokered_kit::{Failure, Tool};
use magnus_brokered_microsoft::{id, list, obj, people, s, Graph};
use serde_json::{json, Value};

const API: Graph = Graph { name: "Outlook", scopes: &["https://graph.microsoft.com/Mail.ReadWrite"] };
const ME: &str = "/v1.0/me/";
const ATTACHMENT_MAX_BYTES: u64 = 4 * 1024 * 1024;

fn get_attachment(a: &Value, t: &str) -> Result<Value, Failure> {
    let msg_id = id(a, "message_id")?;
    let filename = s(a, "filename");
    if filename.trim().is_empty() {
        return Err("filename is required".to_string().into());
    }
    let r = API.call("GET", &format!("{ME}messages/{msg_id}/attachments"), t, None)?;
    let found = r["value"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|att| att["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(filename.trim())))
        .ok_or_else(|| Failure::NotDone(format!("No attachment named {filename:?} on message {msg_id}.")))?;
    let size = found["size"].as_u64().unwrap_or(0);
    if size > ATTACHMENT_MAX_BYTES {
        return Err(Failure::NotDone(format!("Attachment is {size} bytes, over the {ATTACHMENT_MAX_BYTES}-byte limit.")));
    }
    let b64 = found["contentBytes"].as_str().ok_or_else(|| Failure::NotDone("That attachment is not a downloadable file attachment.".into()))?;
    Ok(json!({
        "message_id": msg_id,
        "name": found["name"].as_str().unwrap_or(filename.trim()),
        "media_type": found["contentType"].as_str().unwrap_or("application/octet-stream"),
        "size": size,
        "data_b64": b64,
    }))
}

fn forward_draft(a: &Value, t: &str) -> Result<Value, Failure> {
    let msg_id = id(a, "message_id")?;
    let to = list(a, "to");
    if to.is_empty() {
        return Err("forward_draft needs at least one recipient in `to`".to_string().into());
    }
    let mut body = json!({ "toRecipients": people(&to) });
    let comment = s(a, "body");
    if !comment.is_empty() {
        body["comment"] = json!(comment);
    }
    let r = API.call("POST", &format!("{ME}messages/{msg_id}/createForward"), t, Some(&body))?;
    Ok(json!({ "draft_id": r["id"], "conversation_id": r["conversationId"] }))
}

fn delete_draft(a: &Value, t: &str) -> Result<Value, Failure> {
    let draft_id = id(a, "draft_id")?;
    let meta = API.call("GET", &format!("{ME}messages/{draft_id}?$select=id,isDraft"), t, None)?;
    if meta["isDraft"] != true {
        return Err(Failure::NotDone("That message is not a draft; only drafts can be deleted with outlook_delete_draft.".into()));
    }
    API.call("DELETE", &format!("{ME}messages/{draft_id}"), t, None)?;
    Ok(json!({ "deleted": true }))
}

fn list_folders(_a: &Value, t: &str) -> Result<Value, Failure> {
    let r = API.call("GET", &format!("{ME}mailFolders?$top=100&$select=id,displayName,totalItemCount,unreadItemCount"), t, None)?;
    let folders: Vec<Value> = r["value"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            json!({
                "folder_id": f["id"],
                "name": f["displayName"],
                "total_count": f["totalItemCount"],
                "unread_count": f["unreadItemCount"],
            })
        })
        .collect();
    Ok(json!({ "folders": folders }))
}

fn create_folder(a: &Value, t: &str) -> Result<Value, Failure> {
    let name = s(a, "name");
    if name.trim().is_empty() {
        return Err("name must not be empty".to_string().into());
    }
    let r = API.call("POST", &format!("{ME}mailFolders"), t, Some(&json!({ "displayName": name.trim() })))?;
    Ok(json!({ "folder_id": r["id"], "name": r["displayName"] }))
}

fn mark_read(a: &Value, t: &str) -> Result<Value, Failure> {
    let msg_id = id(a, "message_id")?;
    let is_read = a["read"].as_bool().unwrap_or(true);
    let r = API.call("PATCH", &format!("{ME}messages/{msg_id}"), t, Some(&json!({ "isRead": is_read })))?;
    Ok(json!({ "message_id": r["id"], "read": r["isRead"] == true }))
}

pub(crate) fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let yes = json!({ "type": "boolean" });
    let addrs = json!({ "type": "array", "items": st });
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    vec![
        tool(
            "outlook_get_attachment",
            "Fetch one attachment from an Outlook message by `message_id` and `filename`, then open_attachment or import_attachment.",
            obj(json!({ "message_id": st, "filename": st }), &["message_id", "filename"]),
            obj(json!({ "message_id": st, "name": st, "media_type": st, "size": n, "data_b64": st }), &["message_id", "name", "data_b64"]),
            get_attachment,
        ),
        tool(
            "outlook_forward_draft",
            "Create a forward draft of an Outlook message to `to` with an optional `body` note. Nothing is sent.",
            obj(json!({ "message_id": st, "to": addrs, "body": st }), &["message_id", "to"]),
            obj(json!({ "draft_id": st, "conversation_id": { "type": ["string", "null"] } }), &["draft_id"]),
            forward_draft,
        ),
        tool(
            "outlook_delete_draft",
            "Permanently delete an unsent Outlook draft by `draft_id`.",
            obj(json!({ "draft_id": st }), &["draft_id"]),
            obj(json!({ "deleted": yes }), &["deleted"]),
            delete_draft,
        ),
        tool(
            "outlook_list_folders",
            "List the person's Outlook mail folders and unread counts.",
            obj(json!({}), &[]),
            obj(json!({ "folders": { "type": "array" } }), &["folders"]),
            list_folders,
        ),
        tool(
            "outlook_create_folder",
            "Create a new mail folder in Outlook.",
            obj(json!({ "name": st }), &["name"]),
            obj(json!({ "folder_id": st, "name": st }), &["folder_id", "name"]),
            create_folder,
        ),
        tool(
            "outlook_mark_read",
            "Mark an Outlook message as read (or unread with `read: false`).",
            obj(json!({ "message_id": st, "read": yes }), &["message_id"]),
            obj(json!({ "message_id": st, "read": yes }), &["message_id", "read"]),
            mark_read,
        ),
    ]
}
