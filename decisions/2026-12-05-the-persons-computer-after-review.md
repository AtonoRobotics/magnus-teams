# The person's computer, after review

A review of the person's computer in one module (2026-12-04) found seven
faults. Each is fixed here, with a test that fails without it.

## Approvals of a computer action after untrusted input

What was wrong: on a computer set to Allow, the organisation's policy asks the
person (`POLICY_ASK`), and that ask was task-wide and offered Allow always. A
task-wide Allow of a delete, given before an injected email arrived, covered
every later delete in the task, since an approval matches tool and risk only.
And Allow always on a command saved a rule naming no destination; later, in a
run holding untrusted input and private data, a command with network raised
case 3 with no destination the server can read, and that bare rule answered it.

The choice:

- A rule that names no destination never answers case 3
  (`rules::rule_answers`). Case 3 asks unless a rule covers it, and a rule for
  a tool alone says nothing about where data goes.
- Once a run has read untrusted input, a person's approval of an action on
  their own computer, or in a program on it, covers that one action only: no
  Allow for the task and no Allow always on its card, an answer asking for
  either is refused, and an Allow for the task given before the input arrived
  covers nothing after (`asks::one_action_only`, `Query::one_action`). Words
  from outside may be steering it. A rule the person saved earlier still
  answers the policy's ask, as the person's own standing choice.

## A call whose input is not an object

What was wrong: `use_tool`'s inner input was passed on as given. A string
reached the computer's tool, which writes `job["op"]`, and serde_json panics
writing into a string, which ended the run's task. Now a call whose input,
through `use_tool` or directly, is a string, number, list or boolean is no
tool's call, told what it takes; no input at all is an empty object.

## The person's download of a file Magnus made

What was wrong: the download reused the agent's read, which cuts at 512 KiB
and appends a cut mark, and read binary files as lossy UTF-8. Now the download
is its own job (`DOWNLOAD_OP`): the machine sends the file's whole bytes as
base64, and refuses past `MAX_DOWNLOAD_BYTES` with `TOO_LARGE`, which the
server answers as 413. The limit is the most whose base64 fills one answer's
body (`MAX_ANSWER_BODY_BYTES`), about 2.6 MiB of file; base64 is how bytes
cross the JSON answer. Both limits live in `magnus-local-proto`. An agent from
before this release answers "unknown job download" until it updates.

## A command's output

What was wrong: output was cut by characters, so up to four times the byte
limit, and said nothing of the cut. Now it is cut as a read is
(`magnus_local_proto::cut`), on every system, Windows included.

## The computer's proxy

- A response head ends at its blank line written `\r\n` or a bare `\n`, as a
  request head already did; it no longer runs on into the body.
- A request's Content-Length is ASCII digits only (`u64::from_str` took
  "+12"), and the value read is the one sent on.

## The granted folders, before the first call

What was wrong: the model learned the granted folders only from a refusal.
Now the path field of the computer's tools, and so of `their_computer`, names
each connected computer's folders as the person would write them. It states
the folders and nothing else.
