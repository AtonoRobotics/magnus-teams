# Outlook moves mail, and mail says how to unsubscribe

## What was wrong

In production on 2026-11-30 the person asked Magnus to "delete and
unsubscribe from marketing emails" in Outlook, and Magnus could do neither.

- The Outlook connector had no tool that moves or deletes a message, though
  its sign-in already holds `Mail.ReadWrite`, which allows a move. Gmail
  could already trash and untrash a message.
- `get_message` returned the HTML body, and the kernel cuts a tool's answer
  at `MAX_RESULT_IN_CONTEXT` (16,000 bytes, `crates/magnus/src/run/mod.rs`).
  A marketing email's HTML is often far longer, and its unsubscribe link is
  in the footer, so the link was cut off. The brokered servers' JSON was
  also written in alphabetical key order (serde_json without
  `preserve_order`), so `subject`, `to` and every field after `body` came
  after the long body and could be cut off with it.

## Choice

- Outlook gains `move_message` (`message_id`, `folder`): one of Outlook's
  own folder names (`deleteditems`, which is the trash, `archive`,
  `junkemail`, `inbox`) or a folder's id. It returns the message's new id
  (Outlook changes it on a move) and its folder. It is a `reversible_write`
  that reaches `self`, like Gmail's `trash_message`: the message stays in
  the person's own mailbox and can be moved back the same way. It refuses
  the folders of mail deleted for good (`recoverableitems…`), so "delete"
  means the trash, as it does in Gmail. The Library's words say so: Outlook
  can now move a message to the trash, the archive, junk or another folder,
  and cannot delete an email for good.
- Gmail's and Outlook's `get_message` (and Gmail's `get_thread`, which
  shares the shaper) gain one field, `unsubscribe`, read from the message's
  own headers (RFC 2369 `List-Unsubscribe`, RFC 8058
  `List-Unsubscribe-Post`):
  `{"https": [urls], "mailto": [mailto URIs], "one_click": bool}`, or null
  when the message does not say. `one_click` is true only when the post
  header is `List-Unsubscribe=One-Click` and an https URI exists. A mailto
  URI is kept whole, with its `?subject=`, because a list often reads the
  subject. Outlook asks for `internetMessageHeaders` only to find these and
  returns none of the other headers. The parser is in the shared kit
  (`brokered/kit/src/unsubscribe.rs`), so both read headers the same way.
- The brokered kit turns on serde_json's `preserve_order`, so each server's
  fields keep the order it writes them in, and `unsubscribe`, the subject
  and the recipients come before the body. The body's format is not
  changed.
- Both manifests move to a new version (Outlook 1.2.0, Gmail 1.7.0),
  because their tool definitions changed. Every brokered image is rebuilt
  and its digest pinned again, because the shared kit changed.

## Why

Bulk senders put the way to unsubscribe in their headers, so it can be read
whatever the body says and however long it is. A move to Deleted Items is
what Outlook's own Delete does. It stays in the person's mailbox and can be
undone, so it needs no approval beyond what Gmail's trash already has.
Unsubscribing itself still goes through tools that already exist: the
browser for an https link, and a draft and a send (approved like any send)
for a mailto link.
