# Magnus

[![fast](https://github.com/AtonoRobotics/magnus-teams/actions/workflows/fast.yml/badge.svg?branch=main)](https://github.com/AtonoRobotics/magnus-teams/actions/workflows/fast.yml)

An autonomous digital worker, self-hosted. Each person has their own Magnus: an agent with its own computer (a desktop, files and a browser), the person's connected apps, schedules and memory. People use it from a desktop app for Linux and Windows, a browser, or a chat channel. A shared project is the same chat with more people in it. Whoever asks gets an answer from their own Magnus, with only their own access.

The design starts from one premise: **the model is untrusted.** Anything it reads may contain injected instructions, so what keeps people's data safe cannot depend on the model behaving well. The server enforces that instead, and eight invariants, each a test, say what the server guarantees.

## Status

Pre-1.0 (`0.2.5`) and in active development. Every commit to `main` that passes CI is built, signed and released to the maintainers' own server. It is not yet packaged for other operators: there is no sample configuration or install guide (see [Known gaps](#known-gaps)).

## Architecture

```mermaid
flowchart LR
  subgraph Clients
    D[Desktop app<br/>Tauri, Linux/Windows]
    B[Browser]
    C[Chat channels<br/>Slack, Telegram, email,<br/>WhatsApp, Microsoft Teams]
    L[magnus-local<br/>on the person's computer]
  end
  subgraph Server["magnus (kernel)"]
    R[Run loop]
    X[Execution boundary]
    P[Layered Cedar policy]
    V[Vault]
    E[(Event log<br/>Postgres, append-only)]
  end
  A[Model adapters<br/>Anthropic, OpenAI, Gemini]
  S[Per-run sandbox<br/>Firecracker, no network]
  K[Person's computer VM<br/>via magnus-computerd]
  G[Egress proxy]
  M[Brokered connectors<br/>one microVM per person]
  Clients --> R
  R <--> A
  R --> X
  X --> P
  X --> V
  X --> S
  X --> K
  X --> M
  K --> G
  M --> G
  R --> E
  X --> E
```

- **Kernel** (`crates/magnus`). Every change goes through one writer: it is appended to the event log first, then applied to an in-memory projection that a boot rebuilds by replaying the log. The kernel's database role may only `INSERT` and `SELECT` on the events table, so Postgres itself refuses any rewrite of history. Content people write is stored next to the log, so it can be deleted.
- **Execution boundary** (`crates/magnus/src/boundary.rs`). This is the only path from the agent to anything outside its own context. Every action passes every stage, in order: identify, lease, budget, policy, approval, idempotency, credentials, execute. Any stage error denies. The intent is logged before the external call. Credentials are resolved last and never leave the call.
- **Policy** (`crates/magnus/src/policy`). [Cedar](https://www.cedarpolicy.com/) policies in layers, from the organization through groups to the person. Lower layers can only narrow what the organization allows, and an evaluation error denies. The agent can propose policy but never grant it.
- **Model adapters** (`crates/adapter-*`). Each provider runs as a separate process behind a versioned contract (`magnus.adapter/1`). An adapter is replaced without stopping the kernel.
- **Sandbox** (`sandbox/`). Each run gets a Firecracker microVM with no network device, controlled over vsock.
- **Computers** (`crates/computerd`, `crates/magnus/src/computer`). A person's long-lived VM, with a desktop and a browser. `magnus-computerd` is the only process that touches a VM. Its only way out is a forward proxy the kernel runs, and the socket, not the guest, says which computer is calling.
- **Brokered connectors** (`brokered/`). MCP servers over Google Workspace, Microsoft 365, Slack, Stripe, QuickBooks, Shopify and Xero. Each runs in a microVM of its own for each person, with no network device and no disk. Its image is checked against its digest before every boot. The person's access token comes with each call from the boundary and is never stored in the VM. Connector manifests (`catalog/`) are compiled into the server, so a release's signature covers them.
- **Desktop app** (`desktop/`). Tauri, with a plain-JavaScript UI and no build step. The server serves the same UI to browsers. The app pins the server's certificate and holds no provider or tool credentials. Approvals are made here and never pass through the agent's context.
- **Updates** (`crates/magnus/src/update.rs`). Signed server releases, with one-step rollback. A new release must prove it can read the running server's data before it is switched in.

## The eight invariants

These are the server's safety properties. Each is tested from outside the server, in [`tests/invariants`](tests/invariants), against the real programs. A change to these tests needs the owner's approval, and agent tooling in this repository is denied write access to them (`.claude/settings.json`).

| # | Invariant | Prevents | Tests |
|---|---|---|---|
| 1 | Every external action passes one boundary that fails closed. The per-run sandbox has no network, and a computer's only way out is the proxy, to declared destinations. | Injected instructions exfiltrating data, and agents destroying production data | [`inv1_boundary.rs`](tests/invariants/tests/inv1_boundary.rs) |
| 2 | Credentials never appear in model context, the sandbox or the log. | Credentials harvested through the agent | [`inv2_credentials.rs`](tests/invariants/tests/inv2_credentials.rs) |
| 3 | The append-only event log is the source of truth. Content can be deleted, and once deleted it is gone. A crashed run resumes without repeating side effects. | Lost sessions, retries that repeat a side effect, undeletable content | [`inv3_event_log.rs`](tests/invariants/tests/inv3_event_log.rs), [`inv3_coedit.rs`](tests/invariants/tests/inv3_coedit.rs) |
| 4 | Untrusted content grants no authority. Reading it taints the run, and a run may combine at most two of: untrusted input, private data, external action. | Indirect prompt injection turning the agent against its owner | [`inv4_taint.rs`](tests/invariants/tests/inv4_taint.rs), [`inv4_compartments.rs`](tests/invariants/tests/inv4_compartments.rs) |
| 5 | Code only limits (deny, budget, retry, suspend). The model makes the decisions. | Hidden workflows that make the agent brittle, and code that quietly redirects the work | [`inv5_model_decides.rs`](tests/invariants/tests/inv5_model_decides.rs) |
| 6 | Autonomy comes from policy. The agent can propose policy, never grant it. | An agent enabling its own auto-approve | [`inv6_policy.rs`](tests/invariants/tests/inv6_policy.rs) |
| 7 | Results are checked against the world, not the agent's report. After each irreversible action the server reads the world back and records what it found. | Agents declaring work done that the world does not show | [`inv7_verify.rs`](tests/invariants/tests/inv7_verify.rs) |
| 8 | Policy is layered, from organization down to person, and the agent never exceeds the rights of the person it acts for. | An agent with more access than the person who asked | [`inv8_layers.rs`](tests/invariants/tests/inv8_layers.rs), [`inv8_team.rs`](tests/invariants/tests/inv8_team.rs) |

The header of each test file gives the threat it answers, with references.

## Verification

- **The invariant tests are themselves tested.** [`docs/invariant-mutations.md`](docs/invariant-mutations.md) introduces one small bug at a time into the kernel and checks that the matching invariant test fails. In the first run, 48 of 56 mutant runs were caught, along with every invariant's core-property mutation. Of the 8 that survived, 2 are equivalent mutants (a second guard hides the bug) and 6 are recorded as gaps in the tests, each with its cause. The exact diffs are in the appendix.
- **Fast tier on every push** ([`ci/fast.sh`](ci/fast.sh)). Formatting, lints, the workspace's unit tests and the desktop app's build and tests. The fast tier aims to finish in about five minutes. A commit is released only after its own fast run passes, and releases go out in commit order.
- **Ratchets** ([`ci/ratchet.sh`](ci/ratchet.sh)). A ratchet is a count that may only fall. Clippy warnings, including `unwrap` and `expect` outside tests, may not rise above [`ci/clippy-baseline`](ci/clippy-baseline). No source file may exceed 800 lines. Names of retired designs may not reappear in the code ([`ci/retired.txt`](ci/retired.txt)).
- **Heavy suites** (the installed app, prompt injection, updates and the full invariant suite) run as acceptance tests against a release candidate, not on every push.
- **Toolchain** is pinned ([`rust-toolchain.toml`](rust-toolchain.toml)), and third-party GitHub Actions are pinned to commit hashes.

## Engineering record

- [`decisions/`](decisions): every design decision since 2026-11-06, one file each, with its reason. A later decision overrides an earlier one. [`DECISIONS.md`](DECISIONS.md) holds the ones before that.
- [`PROGRESS.md`](PROGRESS.md) and [`progress/`](progress): what changed and why, including faults found in review and testing. Each entry gives the mechanism of the fault and the fix, and every fix comes with a test that fails without it. Two examples: an email approval that did not cover the attachments' bytes (#177), and private addresses written as IPv4-mapped IPv6 slipping past the web lookup's private-address check (#196).
- [`docs/proposals/`](docs/proposals): design proposals. Some were later retired; the code is the authority on what exists today.

## Building and testing

Requirements: Linux x86_64, Rust as pinned in `rust-toolchain.toml`, and Postgres 16 with pgvector for the tests ([`dev/postgres.sh`](dev/postgres.sh) starts one in a container; `MAGNUS_TEST_PG` points the tests at another). The invariant suite also needs KVM, to boot Firecracker microVMs.

```sh
cargo fmt --all --check
sh ci/ratchet.sh size
sh ci/ratchet.sh retired
sh ci/ratchet.sh clippy
cargo test --workspace --lib --bins
```

The full fast tier is `sh ci/fast.sh`. To build the desktop app, see [`desktop/README.md`](desktop/README.md). To build the connectors' server images, run [`brokered/build.sh`](brokered/build.sh).

The maintainers never build or test on the production server: every build runs on a separate build host ([`ci/on-strix-beta.sh`](ci/on-strix-beta.sh)), and a hook refuses build commands on production ([`ci/production-guard.sh`](ci/production-guard.sh)).

## Repository layout

| Path | Contents |
|---|---|
| `crates/magnus` | The kernel and server: event log, execution boundary, run loop, policy, vault, API |
| `crates/adapter-*` | Model provider adapters and their contract |
| `crates/computerd`, `crates/computerd-proto` | The root service that runs people's computer VMs |
| `crates/local`, `crates/local-proto` | `magnus-local`, the agent on a person's own computer |
| `sandbox/` | The per-run microVM's guest and image |
| `brokered/` | Brokered connector servers and their shared kit |
| `catalog/` | Connector manifests, compiled into the server |
| `browser/` | The browser sidecar and its destination checks |
| `desktop/` | The desktop app, including the Admin section |
| `voice/` | Speech in and out |
| `tests/` | The invariant suite and debugging scenarios |
| `eval/` | Evaluation sets |
| `ci/`, `.github/`, `release/` | Checks, workflows and release scripts |
| `config/`, `dev/` | Install scripts for a server, and the build host's test services |
| `website/` | The product website |

## Known gaps

These need to be closed before Magnus can be run by anyone else:

- **No operator guide.** There is no sample `magnus.toml` and no install guide yet. `magnus doctor` checks a running server's configuration, but nothing walks a new operator through one.
- **No license.** The workspace is marked `UNLICENSED`: the source is visible here, but no rights to use it are granted.
- **No security policy.** There is no `SECURITY.md` or private channel for reporting vulnerabilities.
- **Open test gaps.** The surviving mutants listed in [`docs/invariant-mutations.md`](docs/invariant-mutations.md) are still to be closed.

## Contributing

How changes are made here (rules, commands, and where builds and tests run) is in [`AGENTS.md`](AGENTS.md). It applies to people and coding agents alike.
