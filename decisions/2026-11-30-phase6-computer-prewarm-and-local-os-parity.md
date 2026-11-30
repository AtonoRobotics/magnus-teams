# Phase 6: Persistent Computer CLI Pre-Warm and macOS/Windows Local OS Parity

## Choice

1. **Pre-Warm Lightweight CLI & Pure-Python Office Tools in `common` (`sandbox/Dockerfile`)**:
   - Moved `git`, `jq`, `sqlite3`, `poppler-utils`, and `ripgrep` plus lightweight pure-Python document packages (`python-docx`, `openpyxl`, `pypdf`) into the shared `common` stage of `sandbox/Dockerfile`, removing their duplicate entries from `rootfs`.
   - Heavyweight office/OCR/data-science packages (`libreoffice-*`, `tesseract-ocr`, `ghostscript`, `ffmpeg`, `pandas`, `scipy`, `scikit-learn`) remain strictly in the per-task `rootfs` image (`computer.ext4` stays compact while eliminating cold-start `apt-get` latency on everyday git, JSON, SQLite, PDF text, and `.docx`/`.xlsx` tasks).

2. **Modular OS Confinement with Real Windows Job Object & Profile Isolation (`crates/local/src/confine/`)**:
   - Replaced `crates/local/src/confine.rs` with `crates/local/src/confine/{mod.rs, linux.rs, macos.rs, windows.rs}` and removed the unconditional Windows refusal in `crates/local/src/lib.rs`.
   - On Windows, `exec_confined` creates a private Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, `JOB_OBJECT_LIMIT_ACTIVE_PROCESS` capped at 16, `JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION`, and full `JOB_OBJECT_UILIMIT_*` clipboard/handle/desktop restrictions), strips child token privileges (`AdjustTokenPrivileges`), isolates `USERPROFILE`/`APPDATA`/`LOCALAPPDATA` inside a transient folder under the resolved granted directory, and sinkholes proxy/WebRequest egress unless `network == true`.

3. **macOS `.dmg` Packaging, `MacDetector`, and Opt-In Personal Continuity Bridge (`desktop/src-tauri/`)**:
   - Added `"dmg"` and `icons/icon.icns` to `desktop/src-tauri/tauri.conf.json`.
   - Added `MacDetector` (`macos_paths` + `Info.plist` `CFBundleShortVersionString`) in `desktop/src-tauri/src/detect.rs`.
   - Added `desktop/src-tauri/src/macos_bridge.rs` and server program classifications in `crates/magnus/src/desktop.rs` (`apple_contacts`, `apple_reminders`, `apple_messages`), gated behind per-computer user consent + server Cedar policy (`send_message` classified `Risk::Irreversible`), passing validated arguments to `/usr/bin/osascript -l JavaScript` via `MAGNUS_BRIDGE_ARGS_JSON` with zero string interpolation.

## Reason

This updates `decisions/2026-11-13-minimal-computer-image.md` with the small, high-frequency CLI and pure-Python office readers every persistent computer needs immediately, while bringing Windows local command confinement and macOS packaging/Continuity to full parity with Linux without adding external dependencies or weakening any boundary invariant.
