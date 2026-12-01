//! Google Slides (`slides.googleapis.com/v1`), Google Tasks
//! (`tasks.googleapis.com/tasks/v1`), and Google Forms (`forms.googleapis.com/v1`)
//! tools for the unified Google Workspace server.

use crate::drive::{checked_id, has, obj};
use magnus_brokered_google::{enc, opt_num, query, s, Api};
use magnus_brokered_kit::{Failure, Tool};
use serde_json::{json, Value};

const SLIDES: Api = Api { host: "slides.googleapis.com", base: "/v1", name: "Google Slides", scope: "https://www.googleapis.com/auth/presentations" };
const TASKS: Api = Api { host: "tasks.googleapis.com", base: "/tasks/v1", name: "Google Tasks", scope: "https://www.googleapis.com/auth/tasks" };
const FORMS_BODY: Api = Api { host: "forms.googleapis.com", base: "/v1", name: "Google Forms", scope: "https://www.googleapis.com/auth/forms.body.readonly" };
const FORMS_RESP: Api = Api { host: "forms.googleapis.com", base: "/v1", name: "Google Forms", scope: "https://www.googleapis.com/auth/forms.responses.readonly" };

fn slide_text(slide: &Value) -> String {
    let mut lines = Vec::new();
    for el in slide["pageElements"].as_array().into_iter().flatten() {
        for te in el["shape"]["text"]["textElements"].as_array().into_iter().flatten() {
            if let Some(content) = te["textRun"]["content"].as_str().map(str::trim).filter(|c| !c.is_empty()) {
                lines.push(content.to_string());
            }
        }
    }
    lines.join("\n")
}

fn read_presentation(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "presentation_id")?;
    let r = SLIDES.call("GET", &format!("/presentations/{}", enc(&id)), t, None)?;
    let slides: Vec<Value> =
        r["slides"].as_array().into_iter().flatten().enumerate().map(|(i, sl)| json!({ "index": i + 1, "object_id": sl["objectId"], "text": slide_text(sl) })).collect();
    Ok(json!({
        "presentation_id": r["presentationId"].as_str().unwrap_or(&id),
        "title": r["title"].as_str().unwrap_or_default(),
        "slide_count": slides.len(),
        "slides": slides,
    }))
}

fn create_presentation(a: &Value, t: &str) -> Result<Value, Failure> {
    let title = s(a, "title");
    if title.trim().is_empty() {
        return Err(Failure::NotDone("title must not be empty.".into()));
    }
    let r = SLIDES.call("POST", "/presentations", t, Some(&json!({ "title": title.trim() })))?;
    Ok(json!({
        "presentation_id": r["presentationId"],
        "title": r["title"].as_str().unwrap_or(title.trim()),
    }))
}

fn append_slide(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "presentation_id")?;
    let layout = a["layout"].as_str().filter(|l| !l.trim().is_empty()).unwrap_or("TITLE_AND_BODY");
    let body = json!({
        "requests": [{
            "createSlide": {
                "slideLayoutReference": { "predefinedLayout": layout }
            }
        }]
    });
    let r = SLIDES.call("POST", &format!("/presentations/{}:batchUpdate", enc(&id)), t, Some(&body))?;
    let slide_id = r["replies"][0]["createSlide"]["objectId"].as_str().unwrap_or_default();
    Ok(json!({ "presentation_id": id, "slide_id": slide_id }))
}

fn list_tasklists(a: &Value, t: &str) -> Result<Value, Failure> {
    let qs = query(&[("maxResults", opt_num(a, "max_results"))]);
    let r = TASKS.call("GET", &format!("/users/@me/lists{qs}"), t, None)?;
    let lists: Vec<Value> = r["items"].as_array().into_iter().flatten().map(|l| json!({ "id": l["id"], "title": l["title"], "updated": l["updated"] })).collect();
    Ok(json!({ "tasklists": lists }))
}

fn task_row(tk: &Value) -> Value {
    json!({
        "id": tk["id"],
        "title": tk["title"].as_str().unwrap_or_default(),
        "notes": tk["notes"],
        "status": tk["status"],
        "due": tk["due"],
        "updated": tk["updated"],
        "completed": tk["completed"],
    })
}

fn list_tasks(a: &Value, t: &str) -> Result<Value, Failure> {
    let list_id = a["tasklist_id"].as_str().map(str::trim).filter(|x| !x.is_empty()).unwrap_or("@default");
    let show_completed = a["show_completed"].as_bool().unwrap_or(false);
    let qs = query(&[("maxResults", opt_num(a, "max_results")), ("showCompleted", Some(show_completed.to_string())), ("showHidden", Some(show_completed.to_string()))]);
    let r = TASKS.call("GET", &format!("/lists/{}/tasks{qs}", enc(list_id)), t, None)?;
    let tasks: Vec<Value> = r["items"].as_array().into_iter().flatten().map(task_row).collect();
    Ok(json!({ "tasklist_id": list_id, "tasks": tasks }))
}

fn create_task(a: &Value, t: &str) -> Result<Value, Failure> {
    let list_id = a["tasklist_id"].as_str().map(str::trim).filter(|x| !x.is_empty()).unwrap_or("@default");
    let title = s(a, "title");
    if title.trim().is_empty() {
        return Err(Failure::NotDone("title must not be empty.".into()));
    }
    let mut body = json!({ "title": title.trim() });
    if let Some(notes) = a["notes"].as_str().filter(|n| !n.is_empty()) {
        body["notes"] = json!(notes);
    }
    if let Some(due) = a["due"].as_str().filter(|d| !d.trim().is_empty()) {
        body["due"] = json!(due.trim());
    }
    let r = TASKS.call("POST", &format!("/lists/{}/tasks", enc(list_id)), t, Some(&body))?;
    Ok(task_row(&r))
}

fn complete_task(a: &Value, t: &str) -> Result<Value, Failure> {
    let list_id = a["tasklist_id"].as_str().map(str::trim).filter(|x| !x.is_empty()).unwrap_or("@default");
    let task_id = checked_id(a, "task_id")?;
    let status = if a["completed"].as_bool().unwrap_or(true) { "completed" } else { "needsAction" };
    let r = TASKS.call("PATCH", &format!("/lists/{}/tasks/{}", enc(list_id), enc(&task_id)), t, Some(&json!({ "status": status })))?;
    Ok(task_row(&r))
}

fn get_form(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "form_id")?;
    let r = FORMS_BODY.call("GET", &format!("/forms/{}", enc(&id)), t, None)?;
    let items: Vec<Value> =
        r["items"].as_array().into_iter().flatten().map(|it| json!({ "item_id": it["itemId"], "title": it["title"], "description": it["description"] })).collect();
    Ok(json!({
        "form_id": r["formId"].as_str().unwrap_or(&id),
        "title": r["info"]["title"].as_str().unwrap_or_default(),
        "description": r["info"]["description"],
        "responder_uri": r["responderUri"],
        "items": items,
    }))
}

fn list_form_responses(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "form_id")?;
    let qs = query(&[("pageSize", opt_num(a, "max_results")), ("pageToken", a["page_token"].as_str().filter(|p| !p.is_empty()).map(String::from))]);
    let r = FORMS_RESP.call("GET", &format!("/forms/{}/responses{qs}", enc(&id)), t, None)?;
    let responses: Vec<Value> = r["responses"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|resp| {
            json!({
                "response_id": resp["responseId"],
                "create_time": resp["createTime"],
                "last_submitted_time": resp["lastSubmittedTime"],
                "respondent_email": resp["respondentEmail"],
                "answers": resp["answers"],
            })
        })
        .collect();
    Ok(json!({ "form_id": id, "responses": responses, "next_page_token": r["nextPageToken"] }))
}

pub(crate) fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let b = json!({ "type": "boolean" });
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    vec![
        tool(
            "slides_read_presentation",
            "Read a Google Slides presentation's title and slide text by `presentation_id`.",
            obj(json!({ "presentation_id": st }), &["presentation_id"]),
            has(json!({ "presentation_id": st, "title": st, "slides": { "type": "array" } }), &["presentation_id", "slides"]),
            read_presentation,
        ),
        tool(
            "slides_create_presentation",
            "Create a new Google Slides presentation with `title`.",
            obj(json!({ "title": st }), &["title"]),
            has(json!({ "presentation_id": st, "title": st }), &["presentation_id", "title"]),
            create_presentation,
        ),
        tool(
            "slides_append_slide",
            "Append a new blank or layout slide to a Google Slides presentation.",
            obj(json!({ "presentation_id": st, "layout": st }), &["presentation_id"]),
            has(json!({ "presentation_id": st, "slide_id": st }), &["presentation_id", "slide_id"]),
            append_slide,
        ),
        tool(
            "tasks_list_tasklists",
            "List the person's Google Tasks lists.",
            obj(json!({ "max_results": n }), &[]),
            has(json!({ "tasklists": { "type": "array" } }), &["tasklists"]),
            list_tasklists,
        ),
        tool(
            "tasks_list_tasks",
            "List tasks in a Google Tasks list (`@default` when `tasklist_id` is omitted).",
            obj(json!({ "tasklist_id": st, "show_completed": b, "max_results": n }), &[]),
            has(json!({ "tasklist_id": st, "tasks": { "type": "array" } }), &["tasks"]),
            list_tasks,
        ),
        tool(
            "tasks_create_task",
            "Create a new task in Google Tasks (`@default` list unless `tasklist_id` is given).",
            obj(json!({ "tasklist_id": st, "title": st, "notes": st, "due": st }), &["title"]),
            has(json!({ "id": st, "title": st }), &["id", "title"]),
            create_task,
        ),
        tool(
            "tasks_complete_task",
            "Mark a Google Task completed (or reopen it with `completed: false`).",
            obj(json!({ "tasklist_id": st, "task_id": st, "completed": b }), &["task_id"]),
            has(json!({ "id": st, "status": st }), &["id", "status"]),
            complete_task,
        ),
        tool(
            "forms_get_form",
            "Read a Google Form's title, questions and responder URL by `form_id`.",
            obj(json!({ "form_id": st }), &["form_id"]),
            has(json!({ "form_id": st, "title": st, "items": { "type": "array" } }), &["form_id", "items"]),
            get_form,
        ),
        tool(
            "forms_list_responses",
            "List submitted responses to a Google Form by `form_id`.",
            obj(json!({ "form_id": st, "max_results": n, "page_token": st }), &["form_id"]),
            has(json!({ "form_id": st, "responses": { "type": "array" } }), &["form_id", "responses"]),
            list_form_responses,
        ),
    ]
}
