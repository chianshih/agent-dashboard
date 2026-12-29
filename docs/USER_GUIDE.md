# Agent Dashboard 使用手冊

[產品首頁](../README.md) · [開發與打包](DEVELOPMENT.md)

| 我想做什麼 | 相關章節 |
| --- | --- |
| 安裝或移除 Ubuntu 版本 | [安裝套件](#ubuntu-2404-prototype-for-colleagues) |
| 讓 Main 分派任務，查看不同 Agent 的進度 | [專案與記憶](#project-main-and-memory) · [模型分工](#model-defaults-by-role) |
| 檢查任務成果或找回失敗任務留下的檔案 | [活動與復原](#mission-activity-and-recovery) · [隔離與審查](#worker-isolation-and-automatic-review) |
| 安排定期檢查或自行啟動 Agent | [排程](#scheduled-main-agent-checks) · [手動任務](#manual-agent-runs) |
| 找出等待回覆的專案，接回工作階段 | [總覽](#overview) · [日常操作](#daily-use) · [工作區配置](#layout) |
| 檢查程式碼、費用與本機資料 | [Git](#git) · [終端機與費用](#terminal-and-daily-cost) · [資料儲存](#storage-and-recovery) |

Ubuntu desktop workspace for native Claude Code and Codex CLIs. Interactive tabs connect to tmux through a Rust PTY and xterm.js. Mission tabs show each handoff's native CLI output and result. Use trusted project directories. Each CLI uses its own existing account and permissions.

## Ubuntu 24.04 prototype for colleagues

Download the [prototype release](https://github.com/chianshih/agent-dashboard/releases/tag/v0.1.0-prototype.2) for x86-64 Ubuntu Desktop. Save the .deb and its .sha256 file in the same directory. Open the .deb in a graphical package installer or run these commands in that directory.

```sh
sha256sum -c agent-dashboard_0.1.0.prototype.2_amd64.deb.sha256
sudo apt install ./agent-dashboard_0.1.0.prototype.2_amd64.deb
agent-dashboard
```

APT resolves the required libraries, Git, tmux and desktop notification utility. Installation requires administrator approval and may require network access. The application also appears in Applications as **Agent Dashboard**. Users need their own authenticated Claude Code or Codex CLI on PATH. Check model availability under **Agents → Defaults** before dispatch. Each user starts with their own workspace. No developer toolchain is needed to run the packaged dashboard. Avoid mixing a per-user install with the system package because the per-user command may take precedence.

To remove the package run `sudo apt remove agent-dashboard`. Project files and per-user data stay in place.

## Project Main and memory

1. Set the Main and mission agent defaults under **Agents**. Open **Projects & decisions**, add a trusted project, and choose **Open project Main** on its row.
2. Ask Main directly for the result you want. In chat mode Main delegates file searches, information lookup and model performance investigations to a read-only **research** mission agent. Report and document requests use a **report** worker. Main passes the topic and evidence from the conversation. By default the worker writes Markdown in its isolated worktree and reports the relative file path. Implementation, code review and testing requests use coding, review and QA workers. A direct request can start paid work without a second confirmation. Simple questions, brainstorming and planning stay in chat. Say “discussion only” to keep a request in chat, or choose **Advanced automation → Require Dashboard review** to gate dispatch. Risky, irreversible or product decisions still need your approval.
3. Expand **Mission agents** under Main. Indentation shows who delegated a follow-up. Each card shows the role, state, task preview, model setting and elapsed time. Select it to see the activity timeline, results, review, evidence and worktree changes. Select a changed file for a patch preview. Changes can include inherited snapshots or subsequent edits. The detail view shows the actual Claude model when the startup event is available.
4. Use **×** on a mission tab to hide it across restarts. Its assignment continues running. Select the sidebar card or the project room entry to reopen the tab. Use **Archive** in the project room to hide a finished mission from the list and **Restore** to bring it back.
5. Select **Chat in terminal** after the automated run and review finish. Dashboard resumes the worker’s native Claude conversation or Codex thread in its original worktree. The chat tab appears under that worker. While a job is active its CLI accepts only the automated assignment, so the detail view shows live output until it finishes. Failed runs can also be resumed if the worktree and native session survived. Older handoffs use the worker’s startup event from the saved log when available.

### Mission activity and recovery

While a worker runs, its sidebar card shows the latest recorded action. Open the mission for the last 24 actions and their timestamps. The count tracks observed tool activity, not percent complete. The feed shows file basenames and recognized command names. Full commands and output may still appear in the separate native CLI log. Older missions have no recorded activity feed.

When a run or review fails or stops unexpectedly, opening the mission or calling `handoff_get` checks the isolated worktree for surviving Git changes. **Recovered files · Unverified** identifies regular files for inspection. Open a new Markdown file to read its text. Refresh to check again after edits. Recovery lists up to 100 paths and skips inherited snapshots, ignored untracked files, deletions and symlinks. It never retries a paid task, approves a result or copies changes into the project.

### Model defaults by role

Main and mission providers are independent. In **Agents → Defaults**, leave the mission model ID blank to route new work by role. An explicit mission model ID takes precedence. The role map is shared by the app and runner in `src-tauri/src/mission_models.json`.

| Task | Codex | Claude Code |
|---|---|---|
| Main discussion | `gpt-6.3-astra` | Selected Main model |
| Coding | `gpt-6.2-sol` | `sonnet` |
| File lookup and research | `gpt-6.1-terra` | `haiku` |
| Simple tasks such as summarizing supplied text | `gpt-6-luna` | `haiku` |
| Report drafting | `gpt-6-luna` | `sonnet` |
| Review and QA | `gpt-6.3-astra` | `opus` |

The simple role is read-only. Code edits always use the coding role, even for small changes. Automatic Main reviews use the selected Codex Main model or Claude Opus. Existing Main profiles and open CLI sessions retain their selections. Ordinary CLI tabs use native settings.

Claude uses family aliases. Haiku role defaults use the CLI’s default effort. A project can override the global mission provider and model under **Advanced automation**. Changes apply to new missions.

Mission chat is an interactive follow-up. It uses the original profile, preserves research and review restrictions, and can incur provider usage. It does not rerun the assignment, grant access to expired worker tools, update the recorded result or trigger another Main review. Manual changes stay in the worker worktree. End a chat from its Session panel, or hide it and reattach through **Workspace**.

To start a fresh discussion, choose **Projects & decisions → Remove → Forget**. This ends the managed Main, including a detached Main, and removes its workspace shortcut. Add the same folder again and open Main to start a new conversation using the current Main defaults. Dashboard matches the canonical folder path and copies project memories, including evidence and verification status, on first setup. Old handoffs, task approvals, schedules and reports do not carry over. Native transcripts and previous room files stay on disk. Other CLI sessions keep running. Sidebar removal and forgetting a Workspace shortcut leave the managed Main identity unchanged.

Each managed project has one Main session key. Opening it again switches to the existing tab or reattaches to its tmux session. A Main uses the native Claude Code or Codex CLI with per-session MCP settings. Main reads evidence, discusses and makes routine technical decisions. Workers do the implementation, code review, and QA. Project Main uses read-only native restrictions and accesses Dashboard state only for its registered project. Ordinary CLI sessions and manual agent runs keep their own settings.

If you upgrade with an older Main still running, reopen Dashboard using the new build. Then end only that project's old Main from the Dashboard and choose **Open project Main** again. This reloads the tool policy. Claude resumes the conversation when its transcript exists. Codex starts a fresh project Main thread. SQLite memory and handoffs remain available in both. Other native tabs can reattach to their running tmux sessions.

The Main MCP tools are `project_progress`, `project_status`, `handoff_get`, `delegate`, `request_decision`, `memory_query` and `memory_write`. Project status provides a short list of recent IDs. Use `handoff_get` to retrieve an individual handoff. Main supplies the exact user request or go-ahead, approved scope and a turn identifier on `delegate`. Dashboard requires that structure, but native Main interprets the chat. Dashboard cannot independently verify the quote against both providers' interactive transcripts. Memory searches return excerpts with source and verification status. Query a specific numeric ID for its complete record. New model-written records are proposed. A person can verify or reject them in the project room. Workers can query and propose memory in their own project. Worker credentials expire when the native run finishes.

Project rooms store their memory, handoffs, decisions, review states, chat authorization limits and any saved legacy grant in SQLite under `$XDG_DATA_HOME/agent-dashboard/rooms/<project-id>/`. The default data root is `~/.local/share`. Open **Shared progress · Claude & Codex** in the project room for the current shared view. It refreshes every five seconds while open.

- Main, automated missions, resumed mission chats and ordinary Claude or Codex tabs launched by Dashboard in a configured room share `project_progress`, `memory_query` and `memory_write`. A subfolder uses its closest managed project. Interactive tabs can propose notes and have no Main dispatch rights.
- On MCP connection, the role guide includes up to 1,800 bytes of recent task and memory data. Full transcripts, raw logs and evidence are excluded. Agents can call `project_progress` again for up to six task states and seven entries across progress, decisions, verification and findings. With legacy notes enabled this tool also returns the last 768 bytes of STATUS.md as unverified data. Rejected notes are excluded from the summary and default searches.
- Mission results create proposed progress automatically. Failed runs remain visible as task states. Ordinary conversations share updates when agents write a note. There is no live broadcast to already-open model contexts. Start a new CLI session to get updated MCP settings. Sessions launched outside Dashboard keep their own configuration.

## Worker isolation and automatic review

Research workers inspect existing evidence using Claude plan mode or the Codex read-only sandbox. A request for performance figures covers recorded results. Running new benchmarks requires a separate request unless already explicitly requested. A research or report review cannot start a follow-up worker automatically. Main can check specific local evidence, such as untracked benchmark logs, that a worker cannot see.

Workers require a Git repository with an initial commit. Each gets a detached worktree based on the commit recorded at dispatch. The worker tab flags when the original project had local changes at dispatch. Review or QA can take a completed coding handoff ID as its source. The runner copies tracked changes and eligible untracked files into a separate worktree before starting that worker. Snapshot transfer supports up to 8 MiB. Ignored files and uncommitted changes in the original project stay outside the snapshot. Use an interactive session for projects or changes that the worktree runner cannot handle.

The project can have three active handoffs at a time, including pending Main reviews. Worker worktrees stay available for you to inspect and integrate. Dashboard does not merge or commit their changes into your branch. Worktree isolation separates normal file edits. The native CLIs still apply their own tool permissions, user configuration and access to the local machine. Work only with trusted projects and providers.

A structured worker result writes a durable event and starts a separate, bounded native Main review using the project Main provider and review model. It receives the assignment and worker evidence, then records a technical decision, proposes review or QA, or asks a person to decide. The dashboard leaves the interactive terminal input untouched. The Main review and handoff remain visible in the worker tab and available through that project's MCP server. A failed review preserves the worker result. Worker evidence can be text, a nonempty JSON object or a nonempty list. Dashboard keeps structured evidence as JSON text and accepts a null question when no decision is needed. If a reply within the 16 KiB response limit fails parsing or field validation, the worker summary points to a local `<handoff-id>.invalid-response` file in the project room. Inspect that reply and the worktree before retrying. A parsing failure can occur after files have been written.

Each authorized task starts with a limit of four handoffs. **Advanced automation** lets you set a 1–12 limit for new authorizations or require Dashboard review. It also lets you override the worker provider, model and effort for that project. Otherwise new handoffs use the Mission agent profile under **Agents → Defaults**. Changes to defaults apply to newly created handoffs. Saved limited grants keep their remaining amount and approved goal. Existing rooms with no grant and prior work keep review-only behavior. An old stopped room with an empty history and no saved goal was indistinguishable from an untouched room. Settings saved in the new controls preserve explicit review-only mode.

Dashboard reuses an existing handoff for repeated copies of the same authorization and assignment. A fresh user go-ahead after completion can start the same task again. Each handoff can start one worker and one Main review invocation, each with a 10-minute timeout. A chain allows two follow-up levels. An automatic review or QA role cannot repeat in the same branch. Reaching a limit, recording a decision, or retrying an already submitted handoff does not replenish its budget. Changing to review-only mode stops new automatic dispatch while active work can finish. Native provider consent prompts may still apply.

Queued work and queued reviews can continue on restart. Dashboard preserves limits already spent, marks a stopped in-flight runner interrupted, and saves Main review and any eligible follow-up together. Inspect the worktree and logs before authorizing another attempt. The worktrees and log data remain on disk after archiving. Starting a handoff can incur model usage, and tasks and evidence may reach both providers.

## Scheduled Main Agent checks

Existing schedules and their limits remain under each managed project in **Projects & decisions**. To set a schedule directly, choose a goal, interval and 1–24 checks. Reports run with the saved Main profile while Dashboard is open. You can pause, run the next check now or replace the allowance. Closing Dashboard stops new scheduled checks until it reopens. Checks interrupted during a CLI call require review before resuming.

A project with a room sends its approved goal and current Git report to the scheduled Main check. If the schedule permits proposals, a proposed task appears as a room handoff for human approval. Once approved, it uses the same worktree and completion review as other handoffs. Older projects without a room can still use their existing legacy scheduling and optional Markdown notes.

## Manual agent runs

Open **Agents → Defaults** in the sidebar. Main requires a model selection. The mission model ID and both effort fields are optional. With role defaults enabled, select the mission type for a manual run. Only select values supported by the installed CLI and account. Save defaults stores profiles and note preferences locally. You can also start a one-off run without saving. Ordinary tabs and native subagents keep their own settings.

Select **New agent run**, choose a trusted project folder, enter a task and click **Start … & send task**. This submits actual model requests. Tasks, plans, files and responses may reach both providers and may appear in CLI history, process arguments and terminal output. Never include credentials.

- **Main → Project** with **Dashboard handoff** enabled starts three calls. Main prepares an assignment, Project executes in the selected folder, and Main receives the original task and Project response in a new interactive session. The first two calls use `codex exec` or `claude -p`, each with a 10-minute timeout and a 64 KiB response limit. Noninteractive approvals can fail. Inspect the terminal before retrying, since a failed run can leave edits. Codex may require a trusted Git repository. Reattaching does not resubmit the task.
- With **Dashboard handoff** unchecked, Main gets instructions to invoke the Project CLI directly and can optionally choose unspecified model and effort. This is advisory. CLI sandbox restrictions can prevent a nested CLI from connecting. No permission bypass is applied.
- **Project only** opens a single interactive Project session. Use it for work requiring interactive approvals.

**Share project notes** is opt-in. `MEMORY.md` holds reusable findings, `STATUS.md` tracks progress and blockers, and `DECISIONS.md` records approved decisions, all under `.agent-dashboard/`. These are ordinary project files visible to Git. Review before committing. A managed folder uses its own setting, including for sessions opened in its subfolders. Other folders follow the saved default. The home folder is never used. Linked worktrees keep separate notes.

Legacy notes apply to ordinary tabs, manual runs and legacy jobs when enabled. The setting applies on launch. Claude's own auto memory in `~/.claude/projects` stays separate from Dashboard memory.

- **Load:** a SessionStart hook supplies the last 4 KiB of each file on start and resume.
- **Update:** after a turn that used an editing or shell tool, a Stop hook checks whether `STATUS.md` changed. If not, it asks the agent once to record anything worth keeping. This can add a short model call. The agent can decide that nothing is worth recording.
- **Delegated tasks and handoffs:** if the Project agent leaves `STATUS.md` unchanged, the dashboard appends a short entry with the start of the task and result, marked unverified.
- **Codex:** the hooks need your trust before they run. Open `/hooks` in a dashboard Codex session, review them and press `t`. Until then Codex receives the note instructions only, without the check.

Hooks are passed per launch and no global CLI configuration is changed. Concurrent writes are not synchronized. The implementation lives in `src-tauri/src/notes.rs`.

## Overview

Press Ctrl+Shift+K or choose **Overview** for one card per project with running sessions, pinned projects and managed folders. Projects that need you come first, then unviewed results, then active work.

- Each Claude session shows its state, your last prompt and the start of its latest reply. Codex sessions show state only, because the dashboard cannot link a tab to its Codex thread.
- Cards include the branch, ahead or behind counts, changed files, pending delegations and decisions, and the latest entry in shared STATUS.md. Notes and replies are agent claims, not verified results.
- **Finished, not viewed** marks a session that completed or failed while you were elsewhere. Opening it clears the mark. Marks survive a restart. Turns that finish while the app is closed are not detected.
- Ctrl+Shift+J jumps to the next session that needs you, longest wait first, then unviewed results.
- Desktop notifications name the project and session.

The view reads local files and Git every five seconds while open and makes no model calls.

## Daily use

- **New session** selects Claude Code or Codex and offers recent projects, folder browsing and manual path entry. The provider selection also applies to Open folder and project + buttons. **Details** opens the right panel for the active tab’s title, project path, status and session controls. Hide both panels for a wider terminal.

- Toggle the sidebar with the top-left button or Ctrl+Shift+B. The dashboard remembers the setting.
- **Workspace** stays in the header even with the sidebar hidden. Switch to open tabs, detach running sessions, reattach one or all detached sessions, or end a detached session after confirmation. Forget removes a stopped shortcut without deleting its transcript.

- **Open folder** (Ctrl+Shift+O) starts the selected CLI in a directory. In **New session**, paste a path and press Enter for the same result. Click a project name to fold or expand its session list. Use **+** on the right to expand the project and open a new tab.
- Tab names follow Claude’s generated title or its `/rename` value. Type a local override in Details or clear it to follow Claude again. Switch with the sidebar, tabs or Alt+1 through Alt+9.
- **Search history** (Ctrl+Shift+H) searches Claude titles, directories, session IDs and message text across local projects. Refresh to pick up new messages. Escape returns to the terminal.
- **Resume** runs `claude --resume <id>` in the recorded directory. For stopped Codex sessions, **Pick thread** runs the native Codex thread picker in that project. **Switch** focuses an existing tab. **Reattach** connects to an existing dashboard tmux session.
- The minus button on each tab hides it in Workspace without ending Claude. Alt+1 through Alt+9 still switch tabs.
- Details reads the latest visible model, context percentage, cost estimate and optional rate limits from the local Claude status line. Effort and token counts come from assistant transcript records. Input excludes separately displayed cache reads and writes. A dash means the value is unavailable.
- **Detach** leaves the process running without a tab. Closing the window also leaves processes running. Reopening restores previously visible live tabs. **Close tab → End session** terminates that tmux session, including any running commands.
- **Needs attention** lists approval and input requests, oldest first. Select one to switch or reattach. Enable **Notify on attention & completion** to use `notify-send` for background events while the dashboard is running.
- Activity uses local Claude session metadata and visible prompt text. Codex uses visible prompts. Completed indicates a detected transition from working to idle. Failed indicates an error signal. Neither verifies task success. Detached sessions have no screen inspection. No global hooks are installed. Shared notes use per-session hooks.

## Git

Open the branch button in the top bar to inspect the active project. The header shows local upstream information.

- **Changes** groups conflicts, staged files and unstaged files with added and removed line counts. Select a file for a patch preview with line numbers (up to 200 KB). Renames appear as removal and addition. Stage or unstage one file or a whole group, then write a message and commit. The commit is refused if the staged files changed since the list was shown. Repository commit hooks and signing settings apply. Resolve conflicts from a terminal.
- **Large or private files:** staging more than 50 files at once, or new files that are over 10 MB or have names suggesting secrets, asks for confirmation and can skip the flagged ones. The same check warns before a commit. It reads names and sizes, not contents, so it can miss secrets. Lists show 200 files at a time with a filter. Long operations continue if you close the panel.
- **History** lists the last 30 commits. Select one to read its patch.
- **Branches & worktrees** contains the actions below.
- **Switch branch** requires a clean working tree. It updates files for all sessions sharing that directory. Git refuses switches that would overwrite ignored files.
- **New worktree** creates a local branch from HEAD in a sibling directory. For example, branch `task/docs` in `repo` creates `repo-task-docs`. Uncommitted changes stay in the original folder.
- **Open session** starts the active CLI in a listed worktree. The dashboard does not fetch, push, discard changes or remove worktrees. A folder outside Git remains usable for ordinary terminal sessions.

## Layout

- **Aa** sets the interface size (90–160%, default 120%) separately from the terminal font size. Drag the sidebar edge to resize it, up to 45% of the window. Ctrl+Shift+B hides it.
- Choose **×** beside a project to remove it from the sidebar. Files and conversations stay. Confirming closes the folder’s open and detached Dashboard terminal sessions, including Main and docked shells, and clears saved shortcuts. Use **Hide tab** instead to keep a session running. Folders under **Projects & decisions** are registered separately and have their own **Remove**.
- Drag tabs or project headers to reorder them. Star a project to keep it above unpinned projects. Switch tabs with Alt+1 through Alt+9.
- With two tabs open, choose **Split**, select **Side by side** or **Stacked**, and pick a second tab. Click either pane to focus it. Use **Split → Return to one pane** to clear the pair.
- Drag either sidebar edge or focus the divider and use the arrow keys. **Aa** controls terminal font, size and theme. These settings apply to all panes and shells.
- The app restores the selected pair, order, widths, pins and appearance when the corresponding tmux sessions are available.

## Terminal and daily cost

Click **Terminal** at the bottom or press **Ctrl + backtick**. The first shell opens in the selected project. Use **+** for additional shells and the dropdown to switch between them. Drag the divider to resize. The path beside the dropdown shows the starting directory. Run `pwd` to check the current one. Hiding a shell keeps it alive. **End shell** and closing the app terminate local shells. Both Claude and Codex sessions persist through tmux.

**Today · est. USD** refreshes every 30 seconds. Click it for daily bars, per-directory totals and available limits for the active Claude session. Week starts on Monday and Month starts on the first, both through today. Codex usage is excluded. It estimates standard API token costs from local Claude project and subagent transcripts since local midnight. Repeated message IDs count once. Input, output, cache reads, and 5-minute and 1-hour cache writes use [Anthropic pricing](https://platform.claude.com/docs/en/about-claude/pricing) checked 2026-12-24. Unsupported models or speed tiers produce a partial estimate. Missing transcripts, tool fees, discounts, and subscription billing are outside this estimate.

## Storage and recovery

Project paths, tab names, session IDs and preferences use local WebKit storage. History reads top-level project transcripts under `~/.claude/projects` or `$CLAUDE_CONFIG_DIR/projects`. Parsed text is cached in memory. Tool calls, sidechains, malformed rows and conversations without readable messages or a directory are skipped.

The app uses a separate tmux socket. Inspect it with `tmux -L claude-dashboard list-sessions`. Use `tmux -L claude-dashboard attach -t dashboard-<uuid>` for terminal access. A reboot ends processes. Resume requires a saved Claude conversation. Sessions started independently outside the dashboard are not managed by its tmux server.
