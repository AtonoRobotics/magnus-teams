//! Outlook mail, brokered (connectors spec, Brokered API connectors;
//! Microsoft has no remote mail server a public client can sign in to from
//! any organisation). An MCP server over Microsoft Graph's mail API
//! (`https://graph.microsoft.com/v1.0/me/messages`), the `/init` of its own
//! microVM for each person: each call comes with the person's access
//! token, goes to Graph through the server's egress proxy over TLS
//! checked here, and leaves nothing behind. Its tools are those a person
//! uses in Outlook: find and read mail, write drafts and replies, send a
//! draft, and move a message to another of their folders (the trash, the
//! archive, junk, back to the inbox); and who the person is and who they
//! work with, from their profile, the people they work with most and their
//! contacts (`profile`). A message read whole says how to unsubscribe from
//! its sender, from its own headers (`magnus_brokered_kit::unsubscribe`).
//! Every tool is classified in the catalog manifest
//! (`catalog/microsoft.toml`); sending asks the person first, and
//! the gate reads who it reaches from the draft itself.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use magnus_brokered_kit::unsubscribe::unsubscribe;
use magnus_brokered_kit::{Failure, Tool};
use magnus_brokered_microsoft::{addresses, id, list, next_page, obj, opt_num, page, people, query, s, Graph};
use serde_json::{json, Value};

/// `Mail.ReadWrite` reads, searches, writes drafts and moves a message
/// between folders; `Mail.Send` sends (Microsoft Graph permissions
/// reference: each method's least privileged delegated permission). No tool
/// here deletes mail for good: the trash is a folder it can be moved out of.
pub(crate) const API: Graph = Graph { name: "Outlook", scopes: &["https://graph.microsoft.com/Mail.ReadWrite", "https://graph.microsoft.com/Mail.Send"] };

/// Where every path this server asks for begins, and every page token.
const ME: &str = "/v1.0/me/";

/// The fields of a message in a list.
const SUMMARY: &str = "id,conversationId,subject,from,toRecipients,ccRecipients,receivedDateTime,isRead,isDraft,hasAttachments,bodyPreview";
/// And of one read whole. Its headers are asked for only to find how to
/// unsubscribe; they are not returned.
const WHOLE: &str =
    "id,conversationId,subject,from,toRecipients,ccRecipients,bccRecipients,replyTo,receivedDateTime,sentDateTime,isRead,isDraft,hasAttachments,internetMessageHeaders,body";

/// The most messages one page of a list asks for, when the call names none.
const PAGE_SIZE_DEFAULT: u64 = 25;

/// A message in a list, as a person reads it.
fn summary(m: &Value) -> Value {
    json!({
        "message_id": m["id"], "conversation_id": m["conversationId"], "subject": m["subject"].as_str().unwrap_or_default(),
        "from": m["from"]["emailAddress"]["address"], "to": addresses(&m["toRecipients"]), "cc": addresses(&m["ccRecipients"]),
        "received": m["receivedDateTime"], "read": m["isRead"] == true, "draft": m["isDraft"] == true,
        "has_attachments": m["hasAttachments"] == true, "preview": m["bodyPreview"].as_str().unwrap_or_default(),
    })
}

/// A message read whole: its every recipient (a draft's Bcc too, shown
/// before the person approves sending it), how to unsubscribe from it (null
/// when it does not say), its text and its attachments. The text comes
/// last but for the attachments: a long one is cut where the model reads it.
fn message(m: &Value) -> Value {
    let files: Vec<Value> = m["attachments"].as_array().into_iter().flatten().map(|a| json!({ "name": a["name"], "type": a["contentType"], "size": a["size"] })).collect();
    json!({
        "message_id": m["id"], "conversation_id": m["conversationId"], "subject": m["subject"].as_str().unwrap_or_default(),
        "from": m["from"]["emailAddress"]["address"], "to": addresses(&m["toRecipients"]), "cc": addresses(&m["ccRecipients"]),
        "bcc": addresses(&m["bccRecipients"]), "reply_to": addresses(&m["replyTo"]),
        "received": m["receivedDateTime"], "sent": m["sentDateTime"], "draft": m["isDraft"] == true,
        "unsubscribe": unsubscribe(&m["internetMessageHeaders"]),
        "body_type": m["body"]["contentType"].as_str().unwrap_or("text").to_ascii_lowercase(), "body": m["body"]["content"].as_str().unwrap_or_default(),
        "attachments": files,
    })
}

fn messages(path: String, a: &Value, t: &str) -> Result<Value, Failure> {
    let path = match a["page_token"].as_str().filter(|p| !p.is_empty()) {
        Some(p) => page(p, ME)?,
        None => path,
    };
    let r = API.call("GET", &path, t, None)?;
    Ok(json!({ "messages": r["value"].as_array().into_iter().flatten().map(summary).collect::<Vec<_>>(), "next_page_token": next_page(&r) }))
}

fn top(a: &Value) -> Option<String> {
    opt_num(a, "max_results").or(Some(PAGE_SIZE_DEFAULT.to_string()))
}

/// A folder by Outlook's own name for it (`inbox`, `sentitems`, `drafts`,
/// `archive`, `deleteditems`, `junkemail`) or its id.
fn folder(a: &Value) -> String {
    magnus_brokered_microsoft::enc(a["folder"].as_str().filter(|f| !f.is_empty()).unwrap_or("inbox"))
}

fn list_messages(a: &Value, t: &str) -> Result<Value, Failure> {
    let q = query(&[("$top", top(a)), ("$select", Some(SUMMARY.into())), ("$orderby", Some("receivedDateTime desc".into()))]);
    messages(format!("{ME}mailFolders/{}/messages{q}", folder(a)), a, t)
}

/// Words as Outlook searches them (KQL, such as `from:bo@example.com
/// budget`), across every folder, best match first.
fn search_messages(a: &Value, t: &str) -> Result<Value, Failure> {
    let words = s(a, "query").replace('"', "");
    let q = query(&[("$search", Some(format!("\"{words}\""))), ("$top", top(a)), ("$select", Some(SUMMARY.into()))]);
    messages(format!("{ME}messages{q}"), a, t)
}

fn whole(a: &Value, k: &str, t: &str) -> Result<Value, Failure> {
    let q = query(&[("$select", Some(WHOLE.into())), ("$expand", Some("attachments($select=name,contentType,size)".into()))]);
    API.call("GET", &format!("{ME}messages/{}{q}", id(a, k)?), t, None)
}

fn get_message(a: &Value, t: &str) -> Result<Value, Failure> {
    Ok(message(&whole(a, "message_id", t)?))
}

fn list_drafts(a: &Value, t: &str) -> Result<Value, Failure> {
    let q = query(&[("$top", top(a)), ("$select", Some(SUMMARY.into())), ("$orderby", Some("lastModifiedDateTime desc".into()))]);
    let mut r = messages(format!("{ME}mailFolders/drafts/messages{q}"), a, t)?;
    if let Some(ms) = r["messages"].as_array_mut() {
        for m in ms {
            m["draft_id"] = m["message_id"].clone();
        }
    }
    Ok(json!({ "drafts": r["messages"], "next_page_token": r["next_page_token"] }))
}

/// A draft as the gate reads it before a send: every recipient, the
/// subject, text and attachments the card shows, and a digest of what it
/// does not show.
fn get_draft(a: &Value, t: &str) -> Result<Value, Failure> {
    let m = whole(a, "draft_id", t)?;
    if m["isDraft"] != true {
        return Err("That message is not a draft. Nothing was changed.".to_string().into());
    }
    let files = API.call("GET", &format!("{ME}messages/{}/attachments", id(a, "draft_id")?), t, None)?;
    let mut shown = message(&m);
    shown["digest"] = json!(digest(&m, &files["value"]));
    Ok(json!({ "draft_id": m["id"], "message": shown }))
}

/// A digest of every part of a draft as it would be sent that the card
/// does not show whole: its body's type and every byte of it, who it is
/// from and who replies go to, and each attachment's type, name and bytes,
/// in an order of their own (their ids are not stable; their bytes are).
/// The approval holds for it, so a change to any of them asks again (#177).
fn digest(m: &Value, attachments: &Value) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    let mut field = |b: &[u8]| {
        h.update((b.len() as u64).to_be_bytes());
        h.update(b);
    };
    let from = m["from"]["emailAddress"]["address"].as_str().unwrap_or_default();
    let reply_to = addresses(&m["replyTo"]).join(",");
    for f in [m["body"]["contentType"].as_str().unwrap_or_default(), m["body"]["content"].as_str().unwrap_or_default(), from, &reply_to] {
        field(f.as_bytes());
    }
    let mut parts: Vec<Vec<Vec<u8>>> = attachments
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            // An attached item or link has no bytes here: its size and when
            // it last changed stand for them.
            let bytes = a["contentBytes"].as_str().and_then(|b| STANDARD.decode(b).ok()).unwrap_or_else(|| format!("{} {}", a["size"], a["lastModifiedDateTime"]).into_bytes());
            let kind = a["@odata.type"].as_str().unwrap_or_default();
            vec![kind.as_bytes().to_vec(), a["contentType"].as_str().unwrap_or_default().as_bytes().to_vec(), a["name"].as_str().unwrap_or_default().as_bytes().to_vec(), bytes]
        })
        .collect();
    parts.sort();
    for p in &parts {
        for f in p {
            field(f);
        }
    }
    STANDARD.encode(h.finalize())
}

/// The fields of a draft a call sets: only those it names, its text as
/// plain text.
fn draft_body(a: &Value) -> Value {
    let mut b = json!({});
    if let Some(v) = a["subject"].as_str() {
        b["subject"] = json!(v);
    }
    if let Some(v) = a["body"].as_str() {
        b["body"] = json!({ "contentType": "Text", "content": v });
    }
    for (k, field) in [("to", "toRecipients"), ("cc", "ccRecipients"), ("bcc", "bccRecipients")] {
        if a.get(k).is_some() {
            b[field] = people(&list(a, k));
        }
    }
    b
}

fn draft(m: &Value) -> Value {
    json!({ "draft_id": m["id"], "conversation_id": m["conversationId"] })
}

fn create_draft(a: &Value, t: &str) -> Result<Value, Failure> {
    Ok(draft(&API.call("POST", &format!("{ME}messages"), t, Some(&draft_body(a)))?))
}

/// A draft changed: only a draft, never a message received or sent.
fn update_draft(a: &Value, t: &str) -> Result<Value, Failure> {
    let d = id(a, "draft_id")?;
    let m = API.call("GET", &format!("{ME}messages/{d}?$select=isDraft"), t, None)?;
    if m["isDraft"] != true {
        return Err("That message is not a draft, so it is not changed here. Nothing was changed.".to_string().into());
    }
    Ok(draft(&API.call("PATCH", &format!("{ME}messages/{d}"), t, Some(&draft_body(a)))?))
}

/// A reply as a draft, in the conversation, to its sender (or everyone on
/// it), with the text given above the message answered.
fn reply_draft(a: &Value, t: &str) -> Result<Value, Failure> {
    let how = if a["reply_all"] == true { "createReplyAll" } else { "createReply" };
    let body = json!({ "comment": s(a, "body") });
    Ok(draft(&API.call("POST", &format!("{ME}messages/{}/{how}", id(a, "message_id")?), t, Some(&body))?))
}

/// One request to Graph as the person: its method, path and body.
type Call<'a> = dyn FnMut(&str, &str, Option<&Value>) -> Result<Value, Failure> + 'a;

fn send_draft(a: &Value, t: &str) -> Result<Value, Failure> {
    sending(a, &mut |method, path, body| API.call(method, path, t, body))
}

/// A draft sent, named by the Internet message id it keeps once sent.
/// Graph's send answers with nothing, and the copy in Sent Items has an id
/// of its own, so the id is read from the draft before it is sent; the
/// server finds the sent copy by it afterwards (`get_sent_message`).
fn sending(a: &Value, call: &mut Call) -> Result<Value, Failure> {
    let d = id(a, "draft_id")?;
    let m = call("GET", &format!("{ME}messages/{d}?$select=isDraft,internetMessageId"), None)?;
    if m["isDraft"] != true {
        return Err("That message is not a draft, so it is not sent here. Nothing was sent.".to_string().into());
    }
    call("POST", &format!("{ME}messages/{d}/send"), None)?;
    Ok(json!({ "sent": true, "internet_message_id": m["internetMessageId"] }))
}

/// The folders that hold mail deleted for good (Outlook's well-known names
/// `recoverableitemsdeletions` and its kin): nothing is moved there.
const FOR_GOOD: &str = "recoverableitems";

fn move_message(a: &Value, t: &str) -> Result<Value, Failure> {
    moving(a, &mut |method, path, body| API.call(method, path, t, body))
}

/// A message moved to another folder of the person's own mailbox: the
/// trash (`deleteditems`), `archive`, `junkemail`, `inbox`, or a folder's
/// id. It stays in the mailbox and can be moved back the same way. Outlook
/// gives a moved message a new id, which is returned.
fn moving(a: &Value, call: &mut Call) -> Result<Value, Failure> {
    let to = s(a, "folder").trim().to_string();
    if to.is_empty() {
        return Err("folder is missing. Nothing was moved.".to_string().into());
    }
    if to.to_ascii_lowercase().starts_with(FOR_GOOD) {
        return Err("That folder holds mail deleted for good, so nothing is moved there. Nothing was moved.".to_string().into());
    }
    let m = call("POST", &format!("{ME}messages/{}/move", id(a, "message_id")?), Some(&json!({ "destinationId": to })))?;
    Ok(json!({ "message_id": m["id"], "folder": to, "folder_id": m["parentFolderId"] }))
}

/// How many times a sent message is looked for in Sent Items, and how long
/// apart: Graph files it there shortly after the send, not at once.
const SENT_LOOKUP_ATTEMPTS: u32 = 5;
const SENT_LOOKUP_WAIT_SECS: u64 = 2;

fn get_sent_message(a: &Value, t: &str) -> Result<Value, Failure> {
    let wait = std::time::Duration::from_secs(SENT_LOOKUP_WAIT_SECS);
    find_sent(&s(a, "internet_message_id"), &mut |path| API.call("GET", path, t, None), &mut || std::thread::sleep(wait))
}

/// Sent Items' messages with this Internet message id, read whole.
fn sent_path(internet_id: &str) -> String {
    let q = query(&[
        ("$filter", Some(format!("internetMessageId eq '{}'", internet_id.replace('\'', "''")))),
        ("$select", Some(WHOLE.into())),
        ("$expand", Some("attachments($select=name,contentType,size)".into())),
    ]);
    format!("{ME}mailFolders/sentitems/messages{q}")
}

/// The sent message as it was sent, found in Sent Items by its Internet
/// message id, looked for again a bounded number of times while Graph
/// files it.
fn find_sent(internet_id: &str, get: &mut dyn FnMut(&str) -> Result<Value, Failure>, wait: &mut dyn FnMut()) -> Result<Value, Failure> {
    if internet_id.trim().is_empty() {
        return Err("internet_message_id is missing".to_string().into());
    }
    let path = sent_path(internet_id);
    for attempt in 0..SENT_LOOKUP_ATTEMPTS {
        if attempt > 0 {
            wait();
        }
        let r = get(&path)?;
        if let Some(m) = r["value"].as_array().and_then(|v| v.first()) {
            return Ok(message(m));
        }
    }
    Err(format!("The sent message {internet_id} is not in Sent Items yet. A retry may help.").into())
}

pub(crate) fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let yes = json!({ "type": "boolean" });
    let strs = json!({ "type": "array", "items": { "type": "string" } });
    let maybe = json!({ "type": ["string", "null"] });
    let summary = json!({ "type": "object", "required": ["message_id", "subject", "from", "received"] });
    let listed = obj(json!({ "messages": { "type": "array", "items": summary }, "next_page_token": maybe }), &["messages"]);
    let whole = json!({ "type": "object", "required": ["message_id", "subject", "to", "cc", "bcc", "body", "attachments"] });
    let made = obj(json!({ "draft_id": st, "conversation_id": maybe }), &["draft_id"]);
    let fields = json!({ "to": strs, "cc": strs, "bcc": strs, "subject": st, "body": st });
    let mut change = fields.clone();
    change["draft_id"] = st.clone();
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    let mut all = vec![
        tool(
            "outlook_list_messages",
            "List the messages in an Outlook folder, newest first: inbox unless named (sentitems, drafts, archive, deleteditems, junkemail, or a folder's id).",
            obj(json!({ "folder": st, "max_results": n, "page_token": st }), &[]),
            listed.clone(),
            list_messages,
        ),
        tool(
            "outlook_search_messages",
            "Find Outlook messages in every folder whose words match, as Outlook searches (from:, to:, subject:, or plain words).",
            obj(json!({ "query": st, "max_results": n, "page_token": st }), &["query"]),
            listed,
            search_messages,
        ),
        tool(
            "outlook_get_message",
            "Read one Outlook message: who it is from and to, how to unsubscribe from it (from its headers: https links, mailto addresses, and one_click when one POST to the https link unsubscribes), its text and its attachments.",
            obj(json!({ "message_id": st }), &["message_id"]),
            whole.clone(),
            get_message,
        ),
        tool(
            "outlook_list_drafts",
            "List the person's Outlook drafts, the latest changed first.",
            obj(json!({ "max_results": n, "page_token": st }), &[]),
            obj(json!({ "drafts": { "type": "array" }, "next_page_token": maybe }), &["drafts"]),
            list_drafts,
        ),
        tool(
            "outlook_get_draft",
            "Read one Outlook draft as it would be sent: every recipient, its subject, text and attachments.",
            obj(json!({ "draft_id": st }), &["draft_id"]),
            obj(json!({ "draft_id": st, "message": whole }), &["draft_id", "message"]),
            get_draft,
        ),
        tool("outlook_create_draft", "Write a new Outlook draft in plain text. Nothing is sent.", obj(fields, &["to", "subject", "body"]), made.clone(), create_draft),
        tool("outlook_update_draft", "Change an Outlook draft: only what is given. Nothing is sent.", obj(change, &["draft_id"]), made.clone(), update_draft),
        tool(
            "outlook_reply_draft",
            "Write a reply to an Outlook message as a draft, to its sender (or everyone on it, with reply_all), the text given above the message answered. Nothing is sent.",
            obj(json!({ "message_id": st, "body": st, "reply_all": yes }), &["message_id", "body"]),
            made,
            reply_draft,
        ),
        tool(
            "outlook_send_draft",
            "Send an Outlook draft to everyone it is addressed to. Sent mail cannot be called back.",
            obj(json!({ "draft_id": st }), &["draft_id"]),
            obj(json!({ "sent": yes, "internet_message_id": maybe }), &["sent", "internet_message_id"]),
            send_draft,
        ),
        tool(
            "outlook_move_message",
            "Move an Outlook message to another folder of the person's mailbox: deleteditems (the trash), archive, junkemail, inbox, or a folder's id. It can be moved back the same way. Its id changes: use the one returned.",
            obj(json!({ "message_id": st, "folder": st }), &["message_id", "folder"]),
            obj(json!({ "message_id": st, "folder": st, "folder_id": maybe }), &["message_id", "folder"]),
            move_message,
        ),
        tool(
            "outlook_get_sent_message",
            "Read an Outlook message as it was sent, from Sent Items, by the Internet message id its send returned.",
            obj(json!({ "internet_message_id": st }), &["internet_message_id"]),
            whole,
            get_sent_message,
        ),
    ];
    all.extend(crate::outlook_profile::tools());
    all
}
