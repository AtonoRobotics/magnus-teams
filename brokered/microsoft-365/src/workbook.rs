//! Microsoft Graph Excel Workbook tools (`excel_*`) over OneDrive `.xlsx`
//! files — all covered by existing `Files.ReadWrite`.

use magnus_brokered_kit::{Failure, Tool};
use magnus_brokered_microsoft::{enc, id, obj, s, Graph};
use serde_json::{json, Value};

const API: Graph = Graph { name: "Excel Workbook", scopes: &["https://graph.microsoft.com/Files.ReadWrite"] };
const ME: &str = "/v1.0/me/drive/items/";

fn checked_sheet(a: &Value) -> Result<String, Failure> {
    let sh = s(a, "worksheet");
    let trimmed = sh.trim();
    if trimmed.is_empty() || trimmed.contains(['/', '?', '#']) {
        return Err(Failure::NotDone("worksheet name is required.".into()));
    }
    Ok(trimmed.to_string())
}

fn checked_range(a: &Value) -> Result<String, Failure> {
    let r = s(a, "range");
    let trimmed = r.trim();
    if trimmed.is_empty() || trimmed.len() > 100 || trimmed.contains(['\'', '/', '?', '#']) {
        return Err(Failure::NotDone("range is required (for example A1:D20).".into()));
    }
    Ok(trimmed.to_string())
}

fn checked_rows(a: &Value) -> Result<Vec<Vec<Value>>, Failure> {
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

fn list_worksheets(a: &Value, t: &str) -> Result<Value, Failure> {
    let item_id = id(a, "item_id")?;
    let r = API.call("GET", &format!("{ME}{item_id}/workbook/worksheets"), t, None)?;
    let sheets: Vec<Value> =
        r["value"].as_array().into_iter().flatten().map(|w| json!({ "id": w["id"], "name": w["name"], "position": w["position"], "visibility": w["visibility"] })).collect();
    Ok(json!({ "item_id": item_id, "worksheets": sheets }))
}

fn read_values(a: &Value, t: &str) -> Result<Value, Failure> {
    let item_id = id(a, "item_id")?;
    let sheet = checked_sheet(a)?;
    let path = match a["range"].as_str().map(str::trim).filter(|r| !r.is_empty()) {
        Some(range) => format!("{ME}{item_id}/workbook/worksheets/{}/range(address='{}')", enc(&sheet), enc(range)),
        None => format!("{ME}{item_id}/workbook/worksheets/{}/usedRange", enc(&sheet)),
    };
    let r = API.call("GET", &path, t, None)?;
    Ok(json!({
        "item_id": item_id,
        "worksheet": sheet,
        "address": r["address"],
        "values": r["values"].as_array().cloned().unwrap_or_default(),
    }))
}

fn update_values(a: &Value, t: &str) -> Result<Value, Failure> {
    let item_id = id(a, "item_id")?;
    let sheet = checked_sheet(a)?;
    let range = checked_range(a)?;
    let rows = checked_rows(a)?;
    let path = format!("{ME}{item_id}/workbook/worksheets/{}/range(address='{}')", enc(&sheet), enc(&range));
    let r = API.call("PATCH", &path, t, Some(&json!({ "values": rows })))?;
    Ok(json!({
        "item_id": item_id,
        "worksheet": sheet,
        "address": r["address"],
        "row_count": r["rowCount"],
        "column_count": r["columnCount"],
    }))
}

fn append_rows(a: &Value, t: &str) -> Result<Value, Failure> {
    let item_id = id(a, "item_id")?;
    let table = s(a, "table");
    if table.trim().is_empty() || table.contains(['/', '?', '#']) {
        return Err(Failure::NotDone("table name or id is required.".into()));
    }
    let rows = checked_rows(a)?;
    let path = format!("{ME}{item_id}/workbook/tables/{}/rows/add", enc(table.trim()));
    let r = API.call("POST", &path, t, Some(&json!({ "values": rows })))?;
    Ok(json!({ "item_id": item_id, "table": table.trim(), "index": r["index"], "added_rows": rows.len() }))
}

pub(crate) fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let rows = json!({ "type": "array", "items": { "type": "array" } });
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    vec![
        tool(
            "excel_list_worksheets",
            "List worksheets in an Excel workbook stored in OneDrive by `item_id`.",
            obj(json!({ "item_id": st }), &["item_id"]),
            obj(json!({ "item_id": st, "worksheets": { "type": "array" } }), &["item_id", "worksheets"]),
            list_worksheets,
        ),
        tool(
            "excel_read_values",
            "Read cell values from a worksheet in a OneDrive Excel workbook (entire used range when `range` is omitted).",
            obj(json!({ "item_id": st, "worksheet": st, "range": st }), &["item_id", "worksheet"]),
            obj(json!({ "item_id": st, "worksheet": st, "address": { "type": ["string", "null"] }, "values": rows }), &["item_id", "worksheet", "values"]),
            read_values,
        ),
        tool(
            "excel_update_values",
            "Write cell values into a specific `range` (such as `A1:C5`) of a OneDrive Excel worksheet.",
            obj(json!({ "item_id": st, "worksheet": st, "range": st, "values": rows }), &["item_id", "worksheet", "range", "values"]),
            obj(json!({ "item_id": st, "worksheet": st, "address": { "type": ["string", "null"] }, "row_count": n, "column_count": n }), &["item_id", "worksheet"]),
            update_values,
        ),
        tool(
            "excel_append_rows",
            "Append rows to a named Excel `table` in a OneDrive workbook.",
            obj(json!({ "item_id": st, "table": st, "values": rows }), &["item_id", "table", "values"]),
            obj(json!({ "item_id": st, "table": st, "index": n, "added_rows": n }), &["item_id", "table", "added_rows"]),
            append_rows,
        ),
    ]
}
