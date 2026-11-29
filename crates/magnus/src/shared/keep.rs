//! What a member puts into a workspace stays theirs. The owner, 2026-11-11:
//! "only what they share should be shared through teams. The user should
//! still own it. The teams admin can moderate and delete it only from
//! teams." So a file built from one member's data, held for them in the
//! workspace (spec rev 145, Shared files: it "goes to that member's space"),
//! is copied into their own library when they share it, when they leave or
//! are removed, and when the workspace is deleted: whatever then happens to
//! the shared project's copy, theirs is untouched. And nobody, a person's own agent
//! acting for them included, writes over a file someone else put on the volume.
use super::agent::held_dir;
use super::{File, Workspace};
use crate::events::Ev;
use crate::kernel::{new_id, Kernel};
use anyhow::Result;
use base64::Engine;

/// Whether `name` on the shared volume was put there by someone other than
/// `person`, so writing it would replace their file.
pub(super) fn someone_elses(w: &Workspace, name: &str, person: &str) -> bool {
    w.files.get(name).is_some_and(|f| f.by != person)
}

/// What the refusal says.
pub(super) const SOMEONE_ELSES: &str = "a file by that name is someone else's in this shared project; give yours another name";

impl Kernel {
    /// A copy of `bytes` as `name` in `person`'s own library.
    pub(super) async fn keep_in_library(&self, actor: &str, person: &str, name: &str, bytes: &[u8]) -> Result<String> {
        let id = new_id("file");
        let ev = Ev::FileUploaded(crate::events::FileUploadedPayload {
            id: id.clone(),
            person: person.to_string(),
            name: name.to_string(),
            media_type: crate::boundary::media_type_for(name),
            data_b64: base64::engine::general_purpose::STANDARD.encode(bytes),
            thread: None,
        });
        self.emit(actor, ev).await?;
        Ok(id)
    }

    /// Every file still held for `person` in `ws` goes to their library,
    /// before the held folder goes.
    pub(super) async fn keep_held(&self, actor: &str, ws: &str, person: &str) {
        let held: Vec<File> = self.read(|s| s.shared.workspace(ws).and_then(|w| w.held.get(person)).map(|f| f.values().cloned().collect()).unwrap_or_default());
        let dir = held_dir(self, ws, person);
        for f in held {
            let kept = match tokio::fs::read(dir.join(&f.name)).await {
                Ok(bytes) => self.keep_in_library(actor, person, &f.name, &bytes).await.map(|_| ()),
                Err(e) => Err(e.into()),
            };
            if let Err(e) = kept {
                tracing::error!("workspace {ws}: keeping {} for {person}: {e:#}", f.name);
            }
        }
    }

    /// `keep_held` for everyone who holds something in `ws`.
    pub(super) async fn keep_all_held(&self, actor: &str, ws: &str) {
        let people: Vec<String> = self.read(|s| s.shared.workspace(ws).map(|w| w.held.iter().filter(|(_, f)| !f.is_empty()).map(|(p, _)| p.clone()).collect()).unwrap_or_default());
        for p in &people {
            self.keep_held(actor, ws, p).await;
        }
    }
}
