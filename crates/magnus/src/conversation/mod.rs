//! One conversation, for one person or many
//! (decisions/2026-11-14-one-conversation.md). The personal chat and a shared
//! conversation keep their own stores (decisions/2026-11-13-one-chat-store-not-yet.md):
//! a person's words in their own store, a shared project's in the workspace ledger.
//! Above the store they are one thing, a `Conversation`: its entries as the
//! viewer has them, one entry found by id, what the viewer may do with it,
//! who said it, and what the conversation has beside its entries (`Caps`).
//!
//! What both do alike is written here once: an entry the viewer does not
//! have is a 404 that does not say whether it exists, an action `may` does
//! not allow is a 403, and an entry exports as the same Markdown file.
//!
//! What each action means differs, and stays with its conversation on
//! purpose (`personal`, `channel`):
//! - delete: a person's message goes to their trash and can be restored; a
//!   shared message is gone for everyone and cannot be brought back;
//! - edit: a person edits and resends, and what came after leaves the
//!   thread; a shared message is edited in place and marked edited;
//! - share: a person shares with anyone on the server, through their inbox,
//!   within the receiver's rights and with the entry's taint; a shared
//!   message is quoted to another member of the workspace only;
//! - branch: a person's thread branches on the server; a shared message is
//!   quoted into a new private chat in the app, unsent, so shared words reach
//!   the person's own agent only when they send them (inv8);
//! - save: to the person's Files, or to the workspace's files;
//! - reactions: a person's great or annoying is a private verdict Magnus
//!   learns from; a shared project's emoji are public to the channel.
//!
//! Nothing here moves words between the two: no personal answer is posted
//! into a channel and no shared message is shared to the server's directory.
//! Either would be a new promise about whose words go where.
use crate::api_error::{ApiError, ApiResult};
use crate::chat_entry::May;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

pub mod channel;
pub mod personal;
#[cfg(test)]
mod tests;

type At = chrono::DateTime<chrono::Utc>;

/// What an entry the viewer does not have is called, in every refusal.
pub const NO_SUCH_MESSAGE: &str = "no such message";

/// What a conversation has beside its entries. The app draws from these
/// instead of guessing from what it was handed (`caps` on both views).
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Caps {
    /// Several people write in it: each message names who sent it, and
    /// mentions are marked.
    pub several: bool,
    /// Members react with emoji, which everyone there sees.
    pub reactions: bool,
    /// Messages are pinned for everyone there.
    pub pins: bool,
    /// A message has a thread of replies.
    pub threads: bool,
    /// The viewer may ask their own Magnus privately, beside the others.
    pub whisper: bool,
    /// Who is typing shows.
    pub typing: bool,
}

/// One conversation as one viewer has it.
pub trait Conversation {
    type Entry;

    /// Every entry the viewer has, in order.
    fn entries(&self) -> Vec<Self::Entry>;
    /// The entry `id`, if the viewer has it.
    fn find(&self, id: &str) -> Option<Self::Entry>;
    /// What the viewer may do with it; nothing for an entry no one acts on.
    fn may(&self, e: &Self::Entry) -> Option<May>;
    /// Who said it, as a person reading it calls them.
    fn speaker_name(&self, e: &Self::Entry) -> String;
    /// What it says, as text.
    fn text(&self, e: &Self::Entry) -> String;
    /// When it was said.
    fn said_at(&self, e: &Self::Entry) -> Option<At>;
    fn caps(&self) -> Caps;

    /// The entry `id`, or a 404 that does not say whether it exists.
    fn entry(&self, id: &str) -> ApiResult<Self::Entry> {
        self.find(id).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, NO_SUCH_MESSAGE))
    }

    /// The entry `id` if the viewer has it (else 404) and `allowed` lets
    /// them act on it (else 403 saying `why`).
    fn act(&self, id: &str, allowed: impl Fn(&May) -> bool, why: &str) -> ApiResult<Self::Entry> {
        let e = self.entry(id)?;
        if !self.may(&e).as_ref().is_some_and(allowed) {
            return Err(ApiError::new(StatusCode::FORBIDDEN, why));
        }
        Ok(e)
    }

    /// The entry as it is exported: who said it, when, and its words.
    fn export(&self, id: &str) -> ApiResult<Exported> {
        let e = self.entry(id)?;
        Ok(Exported { who: self.speaker_name(&e), at: self.said_at(&e), text: self.text(&e) })
    }
}

/// One entry to save on this computer, the same from either conversation.
pub struct Exported {
    pub who: String,
    pub at: Option<At>,
    pub text: String,
}

/// The formats an entry exports as, `md` when none is asked for.
#[derive(serde::Deserialize, Default)]
pub struct ExportFormat {
    #[serde(default)]
    pub format: Option<String>,
}

impl Exported {
    /// The file's name in `format`: its first words.
    pub fn name(&self, format: &str) -> String {
        let md = crate::message_file::file_name(&self.text);
        format!("{}.{format}", md.trim_end_matches(".md"))
    }

    /// The entry as a file: Markdown, a Word document, or a PDF of it as
    /// the app draws it (`artifact::exports`).
    pub async fn file(self, k: &crate::kernel::Kernel, person: &str, format: ExportFormat) -> ApiResult<Response> {
        let format = format.format.unwrap_or_else(|| "md".into());
        if !matches!(format.as_str(), "md" | "docx" | "pdf") {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "an entry exports as md, docx or pdf"));
        }
        let when = self.at.map(crate::message_file::at_text).unwrap_or_default();
        let body = crate::message_file::markdown(&self.who, &when, &self.text);
        let name = self.name(&format);
        let stem = name.trim_end_matches(&format!(".{format}")).to_string();
        let made = k.source_file(person, &stem, &body, &format).await.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, format!("the file could not be made: {e:#}")))?;
        let Some((bytes, media_type)) = made else {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "an entry exports as md, docx or pdf"));
        };
        Ok(([(CONTENT_TYPE, media_type.to_string()), (CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\""))], bytes).into_response())
    }
}
