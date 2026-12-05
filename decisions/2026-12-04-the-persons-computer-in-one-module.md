# The person's computer in one module: `their_computer`

2026-12-04. From an architecture review of the kernel. The owner's own
computer is a Windows laptop running `magnus-local.exe`, and the server is
Linux.

## What was wrong

- The server judged the person's folders and paths with its own Unix
  `std::path::Path`. The Windows agent grants folders as `canonicalize`
  gives them, `\\?\C:\Users\…\Documents`, which is not absolute on Linux. So
  `connect` answered 400 "grant between one and 32 absolute folders", and a
  Windows computer never connected. Had it connected, `within` would have
  refused every path: no leading `/`, and a backslashed path is one name.
  The model was never told the granted folders either, so it could not know
  what to write.
- Code run on the person's computer was asked about through the desktop
  bridge, but not through the local agent. The default policy asks before
  anything irreversible. The boundary hands that ask to Auto Review, and only
  `desktop_gate` turned it back into the person's ask. `local_gate` asked
  only when the computer was set to ask. So on a computer set to allow,
  `their_computer {action: "run"}` or a delete went to Auto Review alone,
  while a program's run-code tool asked the person. The tools' descriptions
  said "The person is asked unless a rule allows it".
- The limits disagreed. The agent sends a picture of up to 384 KiB, which is
  exactly 512 KiB of base64, after a sentence. The server cut every answer
  at 512 Ki characters, so it could cut a picture's tail and hand the model a
  broken image. A read allowed 4 MiB on the machine, the server cut it at
  512 Ki characters without saying so, and an answer over 2 MiB was refused
  by the route's default body limit, so the run waited until it gave up.
  Any answer with `IMAGE:` in it was taken for a picture, a read file's
  included.
- The `computer_*` screen tools were offered only when the server had
  `[sandbox]`. On a server with computers they act on the person's own
  computer, so a server with computers and no `[sandbox]` never offered
  them. Their screenshots did not mark the run private, though the screen
  shows the person's things.

## The choice

`crates/magnus/src/their_computer.rs` is the person's computer as the server
judges it:

- `Os`: the agent names its system when it connects (`os`, Rust's
  `std::env::consts::OS`), and the server keeps it on the computer. An agent
  from before names none and is a Unix, as before. Paths are judged by that
  system's rules, lexically: on Windows `\\?\C:\…` and `C:\…`, either slash,
  `\\server\share`, and any case. The machine still makes the check that
  matters, because only it sees its symlinks. A refused path now names the
  granted folders, as the person would write them.
- `their_computer_gate` is the one gate for the person's own computer and
  for the programs on it. It refuses what cannot run, asks where the
  person's setting asks first, and otherwise asks wherever the policy asks,
  for both. The boundary passes it the policy's decision it already made.
  The ask's rule is `POLICY_ASK` (the value `kernel:local_program`, kept as
  the log has it), so Allow always is offered, as it was for programs.
- `answer`: the words of an answer are cut at `MAX_TEXT_BYTES` and say where
  and how much there was. A picture is never cut: whole, or left out with a
  sentence saying so. Only the tools that look (capture, click, type, key,
  scroll) can return one, and the picture is what follows the last `IMAGE:`.
- `specs` and `BUILTINS`: the tools' descriptions. An irreversible tool says
  that the person is asked, from its risk, so the two cannot drift. Capture,
  click, type, key and scroll now say it too.

`crates/local-proto` (`magnus-local-proto`) holds the wire's limits, which
both sides read: `IMAGE`, `MAX_IMAGE_BYTES`, `MAX_TEXT_BYTES` and the answer
route's body limit, with `split` and `cut`. The agent cuts a long read
itself, so it never sends what the server would refuse.

The `computer_*` screen tools are offered where there is a desktop to use,
the person's computer or the run's sandbox (`Need::Screen`). Their results
are labelled untrusted and private. On a server with only a sandbox that
labels the sandbox's screen private too: the safer reading, since a run's
sandbox can show what it read. What happens inside the computer still skips
review, by design.

Replaced and removed: `Kernel::local_gate`, `Kernel::desktop_gate`,
`desktop::ask_of`, `desktop::ASK_RULE`, `local::within`, `local::touched`,
`local::specs`, `local::BUILTINS`, `local::IMAGE`, `local::MAX_RESULT_BYTES`
and the cut in the result route, `capture::IMAGE` and
`capture::MAX_IMAGE_BYTES` in the agent.

## Kept as it was

- No event kinds change. `LocalComputer` gains `os`, read as Unix when an
  older event lacks it.
- The computer's modes and ceilings, the long poll, the yielding while the
  person is at the machine.
- A program's results keep their own limit on the desktop bridge's wire.

## Tests

`their_computer_tests.rs`, through the module:

- Windows folders `\\?\C:\…` and `C:\…` connect to a Linux server, and an
  agent that names no system is still a Unix; paths inside and outside, by
  Windows' rules and by Unix's;
- on a computer set to allow, under the default policy, a command and a
  delete ask the person with `POLICY_ASK`, a read does not, and a path
  outside is refused with the granted folders;
- a picture at the cap crosses the wire and arrives whole; one over it is
  left out and says so; a file that says `IMAGE:` stays words;
- an answer of 2 MiB (an agent from before cut nothing) is taken by the
  route and arrives cut and marked;
- every irreversible tool's description says the person is asked.

`magnus-local-proto` tests `cut` and `split`; the agent's own test reads a
long file cut and marked.
