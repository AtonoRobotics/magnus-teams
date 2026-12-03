# Magnus uses the person's computer, and hears them, from the desktop app

2026-12-03. The owner: "magnus does not connect to my desktop microphone. I
would like to give magnus local access to my computers files and the
ability to control it from the desktop app as well." The owner's app runs on
Windows.

## The microphone

No request from the owner's app ever reached the voice service, so the
microphone failed before any sound was recorded. The app never answered the
webview's microphone request. WebView2 then shows its own prompt, and a
"Block" there is kept for good. On Linux, WebKitGTK offers no microphone
at all until media streams are turned on.

The app's own window is now allowed the microphone when its page asks
(`desktop/src-tauri/src/microphone.rs`): the person asked by pressing talk
or record, and the system's privacy switch still applies. Pages Magnus
makes run in frames of their own origin, which the webview never lets ask.
On Linux the app turns media streams on. On macOS the bundle names why it
listens (`Info.plist`), without which macOS refuses outright. When the
system still refuses, the page names the switch and where it is
(`desktop/ui/microphone.js`), on Windows "Let desktop apps access your
microphone".

## The person's files

The local agent (`magnus-local`, decisions/2026-11-09-local-computers.md)
already worked in folders the person grants, but not for this owner:

- The Windows installer did not carry it. The release now cross-builds it
  and ships it beside the app (`tauri.windows.conf.json`, externalBin). The
  app starts it as `magnus-local.exe`, with no console window.
- The page's quick folders (`~/Documents` and the like) were refused as
  "not a folder". They now stand for the person's own folders, wherever the
  system keeps them (OneDrive's Documents on Windows).
- "Browse folder…" called a command that did not exist. It now opens the
  system's folder dialog (tauri-plugin-dialog).
- The suggested name was blank on Windows. It is now the computer's name.

## Using the computer

The local agent can now look at the main screen and use the mouse and
keyboard: click, type, key and scroll, as Magnus already does on its own
computer. A look is a picture of the main screen at most 1280x800, so the
points the agent names stay coarse enough to aim. A click or a scroll names a
pixel in the last picture, and each system turns that share of the screen
into its own units. Every action answers with the screen after it.
Windows is driven through its own calls: GDI for the picture and SendInput for
input, in a process aware of the screen's scaling. Linux uses xdotool, or
ydotool for clicks and typing where there is no X server. macOS uses a
JavaScript for Automation script that is given its input as JSON in its
environment, so typed text never becomes code. The macOS part has not run on
a Mac.

Each action is a tool of its own with its own risk (`local_click`,
`local_type`, `local_key`, `local_scroll`): irreversible, so the person is
asked unless their setting and a rule allow it, and labelled untrusted and
private because the picture is. Typed text counts as possibly leaving,
because it goes into whatever program has the keyboard, a browser included.
So it gets the same checks as anything sent. A click, a key or a scroll
carries no text of its own.

The model is offered the person's computer as one tool, `their_computer`,
with an action for each of its tools. This applies the rule of
decisions/2026-12-03-one-tool-per-kind-of-work.md to the six file, command
and capture tools and the four new ones. Ten tools become one.

The agent still yields while the person uses the computer. Windows now
reports idle time too. The agent's own clicks and keys do not count as the
person using it, or every action would hold back the next.
