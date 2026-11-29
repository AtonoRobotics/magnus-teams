# Files and voice clips in a Slack DM

The owner asked for files in Slack DMs, which Telegram already takes.

## The choice

- **As Telegram does.**
  - Each file sent to Magnus in a DM becomes the person's file, in their
    Slack conversation, attached to the turn. This is what a file sent in
    the app does (`library::add_file`).
  - A voice clip recorded in Slack (`slack_audio`) is heard as text when
    the server has speech to text, and refused with a reason when it has
    none.
  - An audio file someone attaches is a file, not a clip.
  - Code: `channels/slack/files.rs`.
- **Which messages.** A DM with files is a `file_share` message. It is now
  taken beside plain messages; other subtypes, such as edits, stay
  ignored. When an event carries only a file's id
  (`file_access: check_file_info`), `files.info` gives the rest.
- **The bot token goes only to Slack.**
  - A file is fetched from its private address with the bot token only
    when that address is on Slack's own host or under it, over the same
    scheme as `api_url`. For Slack's real address, that means https
    under slack.com. Any other address is refused before anything is
    sent (`Web::is_slacks`).
  - Redirects are not followed.
  - Slack answers a token without `files:read` with its HTML sign-in
    page. That is refused, never kept as the file.
- **Limits.**
  - A file may be up to 25 MB, as an upload in the app may
    (`library::MAX_FILE`).
  - A voice clip may be up to 10 MB.
  - Up to 10 files per message, as many as Slack allows.
  - A file over a limit, or one Slack will not give, stops the whole
    message, and the person is told why. Magnus never works from part of
    what was sent.
- **Scope.** `files:read` joins `BOT_SCOPES`, so the Socket Mode manifest
  carries it too.

## Owner step

At api.slack.com/apps, add the bot scope **`files:read`** to the app
(OAuth & Permissions), then reinstall it to each workspace. Until then,
Magnus tells a person who sends a file that it could not fetch it.
