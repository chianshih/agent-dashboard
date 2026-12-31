# Agent Dashboard 開發與打包

[產品首頁](../README.md) · [使用手冊](USER_GUIDE.md) · [從原始碼安裝](#per-user-installation-from-source) · [建立 Ubuntu 套件](#build-a-prototype-package) · [桌面測試](#desktop-checks)

以下指令皆從專案根目錄執行。一般使用者可直接[安裝現成的 .deb](USER_GUIDE.md#安裝)。

## Development

Use Node 20+, npm, stable Rust with Cargo, tmux 3.4, Git, the SQLite 3.38+ development library, the [Tauri Linux prerequisites](https://v2.tauri.app/start/prerequisites/), and the desired signed-in CLI on PATH. Validation used Claude Code 2.1.357 and Codex CLI 0.180.0 on Ubuntu.

```sh
npm ci
python3 tests/pty_smoke.py
cargo test --manifest-path src-tauri/Cargo.toml
cargo build --offline --manifest-path src-tauri/Cargo.toml
python3 tests/project_room_smoke.py
npm run tauri dev
```

For a standalone debug build run `npm run tauri build -- --debug --no-bundle`, then `./src-tauri/target/debug/claude-dashboard`. Vite alone cannot launch terminals.

The Python smoke test starts the real CLI without sending a prompt. Rust tests use synthetic transcripts. To check local history explicitly run `cargo test --manifest-path src-tauri/Cargo.toml local_history -- --ignored --nocapture`.

## Per-user installation from source

Run `npm run install:linux` from the repository after setting up the build dependencies. This builds the release with its frontend embedded and installs it for the current user. Launch **Agent Dashboard** from Applications or run `agent-dashboard` in a terminal. Use `~/.local/bin/agent-dashboard` if that directory is missing from your shell’s PATH. Use `agent-dashboard --version` to check the installed version.

The launcher and development build share one window on the desktop session bus. Close the development window before switching to the installed version. Re-run the install command to update, then close and reopen the app. Existing project data stays in place. The installer writes the executable under `~/.local/bin` and the desktop entry and icons under the user’s XDG data directory.

## Build a prototype package

On the target Ubuntu architecture, set up the development dependencies above plus Python 3.11+, dpkg-dev and desktop-file-utils. Run `npm run package:deb` to rebuild the release and write a .deb and SHA-256 checksum under `release/`. The package includes the executable, desktop entry, icons, licenses, third-party notices and corresponding MPL source archives. Packaging needs the Rust toolchain’s rust-docs component and the Cargo registry cache used for the build. See [third-party notices](../THIRD_PARTY_NOTICES.md).

## Desktop checks

After the first build, run `bash tests/desktop_smoke.sh` from a Linux desktop. It builds a separate test binary with isolated storage, mock CLI processes, Python 3.11+ for parsing CLI settings and a private tmux socket. It checks Git, history, native tab behavior, Bash, chat-authorized dispatch, Main's result review, QA of a coding snapshot, scheduled reports and restart recovery. No model prompts are submitted.

Manual checks

1. Open two projects and verify each directory with /status. Rename tabs and switch between them.
2. Test Chinese input, copy with Ctrl+Shift+C, paste, Ctrl+C and resizing.
3. In a disposable project check the waiting indicator on a permission prompt, then decline it.
4. Detach and reattach. Restart the app and compare pane PIDs with `tmux -L claude-dashboard list-panes -a -F '#{pane_pid}'`.
5. End one test session, verify the other still responds, then search and resume a saved conversation.
6. At 720 × 460, use a long session name and check that its status remains visible. Resize while editing the name and verify typing stays in the field.
7. Open the end confirmation and press Escape. Verify the session stays open. While confirming, Alt+1 should leave the target unchanged.
8. With two sessions waiting, select both entries in Needs attention. Open history, search for a nonexistent phrase, and press Escape to return to terminal input.

## Verification history

### Mission results (2026-12-31)

Apply to project backs up every path the patch touches under the room's `<id>.apply-backup/`, restores and verifies them if any step fails, and keeps the backup (blocking further applies) if it cannot. It refuses submodule changes, another repository and an open mission chat. Workspace deletion unregisters only its own worktree (no `git worktree prune`) and asks for confirmation unless the project still holds the applied result. These, cleanup on project removal and the pre-dispatch workspace warnings were checked with Rust tests against temporary Git repositories (Git 2.43.0), including forced failures from read-only directories, plus the room smoke test with mock CLIs. No model calls were made.

Not verified: the new controls in the running desktop app, a real tmux chat blocking apply or deletion, disk-full or a killed process during apply, Git LFS and other content filters, CRLF conversion, very large repositories, and whether a live Main follows the warning guidance.

### Dispatch reliability (2026-12-31)

Schema-enforced output, the single repair call, the idle and total time limits, Resume and Retry were checked with Rust tests against mock CLI scripts and with the room smoke test. Live-provider resume and repair remain unverified, except that Claude Code 2.1.358 `--json-schema` returns `structured_output` in the stream-json result event (one haiku call, verified by the designer). Against a local fake model endpoint (no model calls), Claude Code 2.1.358 returned `structured_output` with `--tools ""`, in plan mode and after `--resume`, and Codex CLI 0.180.0 `codex exec --sandbox <mode> resume <id>` applied the sandbox and `--output-schema`. `codex exec resume` rejects `--no-subagents`; the thread kept the original choice.

### Project room verification (2026-12-24)

On Ubuntu 24.04.5, Rust tests covered selective memory, fixed provenance, project scope, snapshot transfer, blocked outcomes and persistent automation state. The room smoke test uses two real stdio MCP servers and mocked native CLIs. It checks cross-project rejection, denial of calls without chat authorization, concurrent workers, result review, and task-limit persistence after reconnect. The desktop smoke passed with mock providers, checking default dispatch through coding and QA, result review, scheduled reports, Claude Main resume, IME input, and tmux reattachment on app restart. The real Claude CLI 2.1.358 was started only for the PTY banner and resize check. Live-provider room approval and delegation remain unverified.

### Notes verification (2026-12-24)

On Ubuntu with Claude Code 2.1.357 (claude-haiku-5-5), one trial each in a disposable project using `claude -p`: a marker from MEMORY.md was available without opening the file, a marker added later was available after `--resume`, and an ordinary file creation task produced a dated STATUS.md entry. Codex CLI 0.180.0 listed the hooks under `/hooks` as needing review. Codex hook execution and persistence of that trust across launches remain unverified.

### Handoff verification (2026-12-24)

On Ubuntu 24.04.5, Codex CLI 0.180.0 (gpt-6.3-astra, low) prepared the assignment, Claude Code 2.1.357 (sonnet alias, low) read a marker in a temporary project's MEMORY.md, and Codex returned the same marker. The test checked the marker in the intermediate result and the final response. It used a noninteractive final call. The desktop smoke test separately checked the interactive handoff and restart with mock CLIs. No model revision beyond the reported ID or alias, device or precision was exposed. Single functional trial without warmup or performance benchmarking. Direct nested invocation timed out at 95 seconds.

To repeat the live test, run `cargo test --offline --manifest-path src-tauri/Cargo.toml agents::tests::live_handoff -- --ignored --exact --nocapture`. This uses three billable calls, the configured Codex default and the Claude sonnet alias. Run only this test because it changes the test process working directory. It leaves a temporary Git project for inspection.
