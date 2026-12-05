# Magnus on the desktop, and from every device

2026-12-04. Users asked to give Magnus access to their computer, to install
it on their desktop, and to use it from other devices through the web app.

## What already held

- The local agent works on a person's computer inside the folders they
  grant, and can see and use its screen (decisions/2026-12-03-magnus-uses-the-persons-computer.md).
- Its tools follow the person, not the device they chat from
  (`crates/magnus/src/local.rs`, `local_gate`). A request from the web app
  on a phone reaches the computer at home as one from the app does, and an
  "ask" approval can be answered on any device.
- The server serves the web app, and it keeps itself up to date
  (decisions/2026-11-21-web-tab-follows-updates.md). Production asks no
  device certificate of a browser.

## What was missing, and the choice

**Nobody could find the installer.** The installers were served only at
addresses that name a version, and nothing linked to them. The website's
download buttons went nowhere.
- `GET /v1/updates/desktop/download/{windows|linux}` now sends the browser on
  to production's current installer (`crates/magnus/src/installers.rs`).
- It is production's for everyone. An app given another channel moves to
  that channel at its first update.
- In a browser, the Computers page offers "Connect a computer" with these
  downloads, where it used to show nothing. The website's dialog links to
  them and to the web app.

**The computer was there only while the window was open.** Closing the
window ended the local agent, so "use my computer" from a phone worked only
if the app had been left open. A connection also came back only when the
page asked for it.
- Now, while this computer is connected, closing the window hides it. A tray
  icon opens it again, and its "Quit Magnus" ends the agent
  (`desktop/src-tauri/src/background.rs`).
- The saved connection starts with the app.
- Without a tray (a Linux desktop that has none), closing quits as before,
  so a hidden window can always be brought back.

**Starting at sign-in is the person's choice.** It is a box on the Computers
page and is off until they tick it.
- When ticked, the system starts the app hidden at sign-in. On Windows this
  is the person's Run key; on Linux, their autostart folder.
- Starting on its own means Magnus can use the computer whenever the person
  asks. That is more than closing a window implies, so it is never on by
  default.

## Not done

- There is no macOS build.
- With device certificates configured (none are in production), a phone
  cannot reach the web app through the tunnel, because only the desktop app
  can pair. Letting browsers in there would trade that check against reach.
  It waits until someone turns certificates on.
