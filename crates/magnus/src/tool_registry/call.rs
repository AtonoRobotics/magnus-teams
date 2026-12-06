//! A model's tool call, read as the tool it is. This is the one reader of a
//! `Block::ToolCall`'s name and input: the run loop, the boundary, records,
//! the timeline, a shared thread's view and the developer's log all read a
//! call through `Call::of`, so none of them can judge or show a call by a
//! name that is not its tool's.
//!
//! A `use_tool` call is the call of the tool it names, and a call of a tool
//! of several actions is the call of its action's own tool
//! (`Merged::resolve`). The model's reply keeps what it said, so the prompt
//! that replays it stays the same.
//!
//! A call that cannot be read so (a `use_tool` naming no tool, an action its
//! tool does not take) is no tool's call: it is answered with what it takes
//! before admission and the boundary, and nothing gives it a class.
use super::{actions, USE_TOOL};
use magnus_adapter_proto::Block;
use serde_json::{json, Value};

/// What a `use_tool` call that names no tool is told.
const USE_TOOL_TAKES: &str = "use_tool takes name, a tool find_tools found, and input, that tool's input as its definition gives it.";

/// What a model's tool call is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Called {
    /// The tool it is, and that tool's own input.
    Tool { name: String, input: Value },
    /// No tool's call: `named` is what the model called, `takes` what it is told.
    Unresolved { named: String, takes: String },
}

/// One call of a model's reply.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Call {
    pub id: String,
    pub called: Called,
}

impl Call {
    /// The call a reply's block is, if it is one.
    pub(crate) fn of(b: &Block) -> Option<Call> {
        match b {
            Block::ToolCall { id, name, input } => Some(Call { id: id.clone(), called: called(name, input) }),
            _ => None,
        }
    }

    /// The tool it is; None for a call that names none.
    pub(crate) fn tool(&self) -> Option<&str> {
        match &self.called {
            Called::Tool { name, .. } => Some(name),
            Called::Unresolved { .. } => None,
        }
    }

    /// Its tool's own input; None for a call that names no tool.
    pub(crate) fn input(&self) -> Option<&Value> {
        match &self.called {
            Called::Tool { input, .. } => Some(input),
            Called::Unresolved { .. } => None,
        }
    }

    /// Its id, tool and that tool's input; None for a call that names no tool.
    pub(crate) fn into_tool(self) -> Option<(String, String, Value)> {
        match self.called {
            Called::Tool { name, input } => Some((self.id, name, input)),
            Called::Unresolved { .. } => None,
        }
    }

    /// What it is shown as: its tool, or what a call that names none called.
    pub(crate) fn shown(&self) -> &str {
        match &self.called {
            Called::Tool { name, .. } => name,
            Called::Unresolved { named, .. } => named,
        }
    }

    /// Whether its words are its person's alone (`tools::person_only_tool`).
    pub(crate) fn person_only(&self) -> bool {
        self.tool().is_some_and(crate::tools::person_only_tool)
    }
}

fn called(name: &str, input: &Value) -> Called {
    let (name, input, takes) = if name == USE_TOOL {
        match input["name"].as_str() {
            Some(named) if !named.is_empty() && named != USE_TOOL => (named.to_string(), input.get("input").cloned().unwrap_or(Value::Null), USE_TOOL_TAKES.to_string()),
            _ => return Called::Unresolved { named: USE_TOOL.into(), takes: USE_TOOL_TAKES.into() },
        }
    } else {
        (name.to_string(), input.clone(), format!("{name} takes its input as an object, as its definition gives it."))
    };
    // A tool's input is an object; none at all is an empty one. A string, a
    // number or a list is no tool's input, and no tool is handed one.
    let input = match input {
        Value::Null => json!({}),
        Value::Object(_) => input,
        _ => return Called::Unresolved { takes: actions::merged(&name).map_or(takes, |m| m.takes()), named: name },
    };
    let Some(m) = actions::merged(&name) else { return Called::Tool { name, input } };
    match m.resolve(&input) {
        Some((name, input)) => Called::Tool { name, input },
        None => Called::Unresolved { takes: m.takes(), named: name },
    }
}

#[cfg(test)]
#[path = "call_tests.rs"]
mod tests;
