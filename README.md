# Magnus

A self-hosted agent server. Each person gets their own agent with its own computer (a VM with a desktop, files and a browser), their connected apps, schedules and memory. Clients: a desktop app (Linux, Windows), a browser, and chat channels (Slack, Telegram, email, WhatsApp, Microsoft Teams).

Anything the model reads may contain injected instructions, so the server, not the model, enforces what an agent can do.

Version 0.2.5, pre-1.0. It runs on the maintainers' server. There is no install guide for other operators yet.

## Architecture

- **Kernel** (`crates/magnus`): an append-only event log in Postgres is the source of truth. The kernel's database role can only `INSERT` and `SELECT` on it. State is a projection rebuilt by replaying the log.
- **Execution boundary** (`crates/magnus/src/boundary.rs`): the only path from the agent to the outside. Every action passes identify, lease, budget, policy, approval, idempotency, credentials, execute, in that order. Any error denies. The intent is logged before the call.
- **Policy** (`crates/magnus/src/policy`): layered Cedar policies (organization, then group, then person). Lower layers can only narrow what the layers above allow. The agent can propose policy but cannot grant it.
- **Model adapters** (`crates/adapter-*`): Anthropic, OpenAI and Gemini, each in a separate process behind a versioned contract. An adapter can be swapped without restarting the kernel.
- **Sandbox** (`sandbox/`): one Firecracker microVM per run, with no network device.
- **Computers** (`crates/computerd`): each person's long-lived VM. Its only way out is a proxy the kernel controls.
- **Brokered connectors** (`brokered/`): Google Workspace, Microsoft 365, Slack, Stripe, QuickBooks, Shopify and Xero. Each runs in its own microVM for each person, with no network device and no disk. The access token arrives with each call and is never stored in the VM.
- **Desktop app** (`desktop/`): Tauri with plain JavaScript and no build step. It pins the server's certificate and holds no credentials.
- **Updates** (`crates/magnus/src/update.rs`): signed releases with one-step rollback.

## Invariants

Each invariant is tested from outside the server, against the real programs, in [`tests/invariants`](tests/invariants).

| # | Guarantee | Tests |
|---|---|---|
| 1 | Every external action passes one boundary that fails closed. Sandboxes have no network. | [`inv1_boundary.rs`](tests/invariants/tests/inv1_boundary.rs) |
| 2 | Credentials never reach model context, the sandbox or the log. | [`inv2_credentials.rs`](tests/invariants/tests/inv2_credentials.rs) |
| 3 | The event log is the source of truth. Deleted content is gone. A crashed run resumes without repeating side effects. | [`inv3_event_log.rs`](tests/invariants/tests/inv3_event_log.rs), [`inv3_coedit.rs`](tests/invariants/tests/inv3_coedit.rs) |
| 4 | Untrusted content grants no authority. A run may combine at most two of: untrusted input, private data, external action. | [`inv4_taint.rs`](tests/invariants/tests/inv4_taint.rs), [`inv4_compartments.rs`](tests/invariants/tests/inv4_compartments.rs) |
| 5 | Code only limits (deny, budget, retry, suspend). The model decides. | [`inv5_model_decides.rs`](tests/invariants/tests/inv5_model_decides.rs) |
| 6 | Autonomy comes from policy the agent cannot grant itself. | [`inv6_policy.rs`](tests/invariants/tests/inv6_policy.rs) |
| 7 | After each irreversible action, the server reads the world back and records what it found. | [`inv7_verify.rs`](tests/invariants/tests/inv7_verify.rs) |
| 8 | The agent never exceeds the rights of the person it acts for. | [`inv8_layers.rs`](tests/invariants/tests/inv8_layers.rs), [`inv8_team.rs`](tests/invariants/tests/inv8_team.rs) |

[`docs/invariant-mutations.md`](docs/invariant-mutations.md) checks the tests themselves. It plants one bug at a time in the kernel and checks whether the matching test fails. In the recorded run, 48 of 56 planted bugs were caught. Of the 8 missed, 2 are hidden by a second guard in the kernel, and the other 6 are gaps in the tests, still open.

## Build and test

You need Linux x86_64, the Rust toolchain pinned in `rust-toolchain.toml`, and Postgres 16 with pgvector. [`dev/postgres.sh`](dev/postgres.sh) starts one, or set `MAGNUS_TEST_PG` to use another. The invariant suite also needs KVM.

```sh
sh ci/fast.sh                       # what CI runs on every push
cargo test --workspace --lib --bins
```

To build the desktop app, see [`desktop/README.md`](desktop/README.md).

CI only lets these counts fall: clippy warnings (`ci/clippy-baseline`), source files over 800 lines, and names of retired designs (`ci/retired.txt`). A commit is released only after its CI run passes.

## Layout

```
crates/magnus     kernel and server
crates/adapter-*  model adapters
crates/computerd  VM service for computers
crates/local      agent for a person's own machine
sandbox/          per-run microVM
brokered/         connector servers
catalog/          connector manifests
browser/          browser sidecar
desktop/          desktop app
tests/            invariant suite
decisions/        design decisions with reasons (DECISIONS.md before 2026-11-06)
progress/         change log with fault analyses (also PROGRESS.md)
```

## Not done yet

- No sample config or install guide for other operators.
- No license (`UNLICENSED`). The code is visible, but no rights to use it are granted.
- No `SECURITY.md` or vulnerability-reporting channel.

Rules for changing the code are in [`AGENTS.md`](AGENTS.md).
