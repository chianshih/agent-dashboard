#!/usr/bin/env bash
# Linux desktop smoke test with a private tmux server, test data and no model requests.
set -euo pipefail
cd "$(dirname "$0")/.."
npm run build >/dev/null
root=$(mktemp -d)
cleanup() {
  if [[ -n ${app:-} ]]; then
    kill "$app" 2>/dev/null || true
    wait "$app" 2>/dev/null || true
  fi
  TMUX_TMPDIR="$root" tmux -L claude-dashboard kill-server 2>/dev/null || true
  # WebKit's storage process can flush the origin after the main process exits.
  python3 - "$root" <<'PYTHON'
import errno, shutil, sys, time
for attempt in range(10):
    time.sleep(.1)
    try:
        shutil.rmtree(sys.argv[1])
        break
    except OSError as e:
        if attempt == 9 or e.errno not in (errno.ENOTEMPTY, errno.ENOENT):
            raise
PYTHON
}
trap cleanup EXIT
mkdir "$root/src-tauri" "$root/test project" "$root/bin"
cp -r src-tauri/{src,icons,Cargo.toml,Cargo.lock,tauri.conf.json,build.rs} "$root/src-tauri/"
sed -i 's/local.michael.dashboard/local.michael.dashboard.smoke/' "$root/src-tauri/tauri.conf.json"
cp -r dist "$root/"
cp tests/desktop_smoke.js "$root/dist/probe.js"
echo '<script type="module" src="/probe.js"></script>' >> "$root/dist/index.html"
sed -i 's/^name = "claude-dashboard"/name = "dashboard-smoke"/' "$root/src-tauri/Cargo.toml" "$root/src-tauri/Cargo.lock"
CARGO_TARGET_DIR="$PWD/src-tauri/target" cargo build --offline --manifest-path "$root/src-tauri/Cargo.toml" --features tauri/custom-protocol
export SHELL=/bin/bash CLAUDE_CONFIG_DIR="$root/config" XDG_DATA_HOME="$root/data" TMUX_TMPDIR="$root" PATH="$root/bin:$PATH"
unset TMUX
export CODEX_HOME="$root/codex"
mkdir -p "$CODEX_HOME" "$CLAUDE_CONFIG_DIR/cache/model-catalog"
echo '{"models":[{"slug":"gpt-6.3-astra","visibility":"list"},{"slug":"fixture-visible","visibility":"list"},{"slug":"fixture-hidden","visibility":"hide"}]}' > "$CODEX_HOME/models_cache.json"
echo '{"catalog":{"surface":"cc","config":{"models":[{"id":"claude-fixture","section":"main"}]}}}' > "$CLAUDE_CONFIG_DIR/cache/model-catalog/catalog.json"
mkdir -p "$CLAUDE_CONFIG_DIR/projects/fixture" "$CLAUDE_CONFIG_DIR/sessions"
(
  cd "$root/test project"
  git init -q -b main
  git config user.name Test
  git config user.email test@example.invalid
  git config commit.gpgsign false
  echo /previews/ >>.git/info/exclude
  mkdir previews
  cp "$root/src-tauri/icons/icon.png" previews/icon.png
  printf '# Smoke report\n\n```mermaid\ngraph LR\nA-->B\n```\n' >previews/report.md
  printf 'const n = 42;\n' >previews/sample.ts
  python3 - <<'PYTHON'
from pathlib import Path
doc = b"%PDF-1.4\n"
offsets = []
for i, body in enumerate(["/Type /Catalog /Pages 2 0 R","/Type /Pages /Kids [3 0 R] /Count 1",
                           "/Type /Page /Parent 2 0 R /Resources <<>> /MediaBox [0 0 210 300]"],1):
    offsets.append(len(doc))
    doc += f"{i} 0 obj\n<< {body} >>\nendobj\n".encode()
xref = len(doc)
doc += b"xref\n0 4\n0000000000 65535 f \n"
for off in offsets:
    doc += f"{off:010d} 00000 n \n".encode()
doc += f"trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
Path("previews/sample.pdf").write_bytes(doc)
PYTHON
  echo original > "test file"
  touch z-codex z-claude
  git add .
  git -c user.name=Test -c user.email=test@example.invalid commit --no-gpg-sign -qm Initial
  echo updated >> "test file"
  echo codex-only > z-codex
  echo claude-only > z-claude
)
id=f7f534c6-c083-47e6-b31b-47273fb676e6
cat >"$CLAUDE_CONFIG_DIR/projects/fixture/$id.jsonl" <<DATA
{"type":"user","cwd":"$root/test project","message":{"content":"Test workspace"}}
{"type":"assistant","timestamp":"$(date -u +%FT%TZ)","cwd":"$root/test project","message":{"id":"example","model":"claude-opus-5-6","content":[],"usage":{"input_tokens":1000000,"output_tokens":0}}}
DATA
cat > "$root/bin/claude" <<'MOCK'
#!/bin/sh
case "$*" in
  --version) echo "fixture 1"; exit 0;;
  *--help) echo "--json-schema --output-schema"; exit 0;;
esac
if [ "$1" = "-p" ]; then
  case "$*" in
    *--no-session-persistence*)
      case "$*" in *--strict-mcp-config*"--output-format json"*"--model haiku"*) ;; *) exit 37;; esac
      input=$(cat)
      case "$input" in *codex-only*|*+updated*) exit 38;; *+claude-only*) ;; *) exit 39;; esac
      printf '%s\n' '{"type":"result","total_cost_usd":0.0123,"result":"{\"subject\":\"Add Claude fixture\"}"}'
      exit 0;;
    *--dashboard-room-mcp*)
      input=$(cat)
      case "$*" in *notes-hook*) exit 6;; esac
      case "$input" in *LEGACY_MEMORY_MARKER*) exit 7;; esac
      case "$input" in
        *"Build the room fixture"*)
          case "$*" in *"--model sonnet"*) ;; *) exit 31;; esac
          printf '%s\n' 'isolated implementation' > isolated.txt
          echo '{"type":"result","result":"{\"outcome\":\"completed\",\"summary\":\"Worker created isolated file\",\"evidence\":\"isolated.txt\",\"question\":\"\"}"}';;
        *"Verify the room fixture"*)
          case "$*" in *"--model opus"*) ;; *) exit 32;; esac
          thread=2a98d081-1234-41b9-8f54-3d5a85041042
          echo '{"type":"system","subtype":"init","model":"claude-opus-5-6","session_id":"2a98d081-1234-41b9-8f54-3d5a85041042"}'
          echo '{"type":"user","message":{"content":"QA assignment"}}' > "$CLAUDE_CONFIG_DIR/projects/fixture/$thread.jsonl"
          echo '{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"/fixture/isolated.txt"}}]}}'
          sleep 2
          grep -q 'isolated implementation' isolated.txt || exit 8
          echo '{"type":"result","result":"{\"outcome\":\"completed\",\"summary\":\"QA verified coding snapshot\",\"evidence\":\"isolated.txt matched\",\"question\":\"\"}"}';;
        *) exit 9;;
      esac
      exit 0;;
  esac
  if [ "$PWD" = "$TMUX_TMPDIR/test project-review" ]; then
    grep -q "Routine test" || exit 5
    echo "DECISION_REQUIRED: Change scope?"
    exit 0
  fi
  grep -q "Mock assignment" || exit 3
  echo "Fixture output from project"
  exit 0
fi
if [ "$1" = "--resume" ] && [ "$2" = "2a98d081-1234-41b9-8f54-3d5a85041042" ]; then
  case "$PWD" in "$XDG_DATA_HOME"/agent-dashboard/rooms/1/worktrees/*) ;; *) exit 21;; esac
  case "$*" in *--dashboard-room-mcp*) exit 22;; *--project-memory*) ;; *) exit 23;; esac
  grep -q 'isolated implementation' isolated.txt || exit 23
  python3 - "$@" <<'PYMEMORY' || exit 24
import json, subprocess, sys
cfg = json.loads(sys.argv[sys.argv.index("--mcp-config")+1])["mcpServers"]["dashboard"]
requests = [{"method":"initialize","params":{}},{"method":"tools/list","params":{}},
            {"method":"tools/call","params":{"name":"project_progress","arguments":{}}}]
lines = subprocess.check_output([cfg["command"],*cfg["args"]],input="".join(json.dumps(dict(r,jsonrpc="2.0",id=i))+"\n" for i,r in enumerate(requests)),text=True)
init, tools, progress = [json.loads(s)["result"] for s in lines.splitlines()]
assert {t["name"] for t in tools["tools"]} == {"memory_write","memory_query","project_progress"}
assert "Verify the room fixture" in init["instructions"]
assert any(m["role"]=="coding" for m in json.loads(progress["content"][0]["text"])["tasks"])
PYMEMORY
  python3 - "$@" <<'PYHOOK' || exit 25
import json, shlex, subprocess, sys
config = json.loads(sys.argv[sys.argv.index("--settings")+1])
hook = config["hooks"]["PreToolUse"][-1]["hooks"][0]["command"]
subprocess.run(shlex.split(hook),input=b'{"hook_event_name":"PreToolUse","tool_name":"Read"}',check=True)
PYHOOK
  echo 'QA chat ready'
  read -r question
  echo "Reply to $question"
  sleep 60
  exit 0
fi
case "$*" in
  *--dashboard-room-mcp*)
    case "$*" in *"role research"*) ;; *) exit 18;; esac
    python3 - "$@" <<'PYMAIN' || exit 26
import json, shlex, sys, subprocess
assert sys.argv[sys.argv.index("--tools")+1]=="Read,Grep,Glob"
assert "--strict-mcp-config" in sys.argv
hooks=json.loads(sys.argv[sys.argv.index("--settings")+1])["hooks"]
command=hooks["UserPromptSubmit"][-1]["hooks"][0]["command"]
event={"session_id":sys.argv[2],"hook_event_name":"UserPromptSubmit","prompt":"Test the fixture"}
reply=subprocess.check_output(shlex.split(command),input=json.dumps(event),text=True)
assert "turn ID" in json.loads(reply)["hookSpecificOutput"]["additionalContext"]
PYMAIN
    case "$1" in
      --session-id)
        case "$*" in *--system-prompt-snapshot*) exit 14;; esac
        printf '%s\n' '{"type":"user","message":{"content":"Synthetic transcript"}}' > "$CLAUDE_CONFIG_DIR/projects/fixture/$2.jsonl"
        echo new >> "$TMUX_TMPDIR/claude-room-launch"
        echo "Mock Claude Main new";;
      --resume)
        case "$*" in *"--system-prompt-snapshot off"*) ;; *) exit 15;; esac
        test -f "$CLAUDE_CONFIG_DIR/projects/fixture/$2.jsonl" || exit 16
        echo resume >> "$TMUX_TMPDIR/claude-room-launch"
        echo "Mock Claude Main resumed";;
      *) exit 17;;
    esac
    sleep 45
    exit 0;;
esac
# Overview follows the live session ID once the mock's title is polled.
session=other
if [ "$1" = "--resume" ]; then session=$2; fi
printf '{"pid":%s,"sessionId":"%s","status":"permission_prompt","name":"Test task"}\n' "$$" "$session" > "$CLAUDE_CONFIG_DIR/sessions/$$.json"
echo "Mock Claude"
exec python3 -c 'import os, tty
tty.setraw(0)
with open(os.path.join(os.environ["TMUX_TMPDIR"], "ime-input"), "ab", buffering=0) as data:
    while chunk := os.read(0, 4096):
        data.write(chunk)'
MOCK
cat > "$root/bin/codex" <<'MOCK'
#!/bin/sh
case "$*" in
  --version) echo "fixture 1"; exit 0;;
  *--help) echo "--json-schema --output-schema"; exit 0;;
esac
if [ "$1" = "exec" ]; then
  prompt=$(cat)
  case "$prompt" in
    *"Git commit subject"*)
      case "$*" in *"--sandbox read-only"*--ephemeral*--json*"--model gpt-6-luna"*) ;; *) exit 37;; esac
      case "$prompt" in *claude-only*|*+updated*) exit 38;; *+codex-only*) ;; *) exit 39;; esac
      printf '%s\n' '{"type":"item.completed","item":{"type":"agent_message","text":"{\"subject\":\"Add Codex fixture\"}"}}'
      printf '%s\n' '{"type":"turn.completed","usage":{"input_tokens":100000,"cached_input_tokens":50000,"output_tokens":10000,"reasoning_output_tokens":40}}'
      exit 0;;
    *"You are this project's Main handling"*)
      final=
      while [ "$#" -gt 0 ]; do
        if [ "$1" = "--output-last-message" ]; then final=$2; break; fi
        shift
      done
      test -n "$final" || exit 10
      case "$prompt" in
        *"Worker created isolated file"*) printf '%s\n' '{"action":"follow_up","summary":"Main requested independent QA","follow_up":{"role":"qa","task":"Verify the room fixture","acceptance":"Check isolated.txt","risk":"routine"}}' > "$final";;
        *"QA verified coding snapshot"*) printf '%s\n' '{"action":"close","summary":"Main reviewed the QA evidence"}' > "$final";;
        *) exit 11;;
      esac
      exit 0;;
    *"Scheduled Main Agent check"*)
      case "$prompt" in *LEGACY_MEMORY_MARKER*) exit 12;; esac
      echo '{"action":"done","summary":"Scheduled review completed"}'
      exit 0;;
    *"Fixture handoff"*) ;;
    *) exit 4;;
  esac
  echo "Mock assignment"
  exit 0
fi
case "$*" in
  *--dashboard-room-mcp*)
    printf '%s\n' "$@" > "$TMUX_TMPDIR/main-codex-args"
    python3 - "$@" 2>"$TMUX_TMPDIR/main-fixture-errors" <<'PYTHON'
import sys, json, subprocess, tomllib
assert sys.argv[sys.argv.index("--model")+1]=="fixture-visible"
assert sys.argv[sys.argv.index("--sandbox")+1]=="read-only"
assert "--no-subagents" not in sys.argv
cfg = tomllib.loads(next(x for x in sys.argv if x.startswith("mcp_servers.")))["mcp_servers"]["dashboard"]
assert not any("notes-hook" in x or "LEGACY_MEMORY_MARKER" in x for x in sys.argv)
requests=[
 {"id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}},
 {"method":"notifications/initialized"},
 {"id":2,"method":"tools/list"},
 {"id":3,"method":"tools/call","params":{"name":"project_status","arguments":{}}},
 {"id":5,"method":"tools/call","params":{"name":"delegate","arguments":{"role":"coding","risk":"routine","task":"Build the room fixture","acceptance":"Create isolated.txt","user_authorization":{"turn":"fixture-approval","quote":"Build and test the room fixture","scope":"Build and test the room fixture"}}}},
]
lines = subprocess.check_output([cfg["command"],*cfg["args"]],input="".join(json.dumps(dict(r,jsonrpc="2.0"))+"\n" for r in requests),text=True)
init,tools,status,job=[json.loads(s)["result"] for s in lines.splitlines()]
assert len(init["instructions"].encode()) < 3400
assert "role research" in init["instructions"]
guide = tomllib.loads(next(x for x in sys.argv if x.startswith("developer_instructions=")))["developer_instructions"]
assert len(guide.encode()) < 1400 and init["instructions"].startswith(guide)
assert "project_progress" in init["instructions"]
assert len(tools["tools"])==7 and not status["isError"]
board = json.loads(status["content"][0]["text"])
assert board["project"]==1 and board["automation"]["mode"]=="chat"
job=json.loads(job["content"][0]["text"])
assert job["state"]=="approval" and job["unverified"]==1
PYTHON
    echo "Main fixture"
    sleep 150
    exit 0;;
esac
printf '%s\n' "$@" > "$TMUX_TMPDIR/codex-args"
echo "Codex fixture"
sleep 90
MOCK
chmod +x "$root/bin/"*
run_check(){
  src-tauri/target/debug/dashboard-smoke > "$root/log" 2>&1 &
  app=$!
  for _ in {1..240}; do
    if [[ -e "$root/test project/$1" ]]; then
      test "$(tmux -L claude-dashboard list-sessions -F '#{session_attached}' |grep -c '^1$')" = 3
      return 0
    fi
    if [[ -s "$root/failure" ]]; then cat "$root/failure"; break; fi
    sleep .25
  done
  cat "$root/log"
  tmux -L claude-dashboard list-panes -a -F '#{session_attached} #{pane_current_command} #{pane_width} #{pane_height}'
  if [[ -s "$root/main-fixture-errors" ]]; then cat "$root/main-fixture-errors"; fi
  for pane in $(tmux -L claude-dashboard list-panes -a -F '#{pane_id}'); do
    tmux -L claude-dashboard capture-pane -p -t "$pane" | tail -8
  done
  python3 - "$root/data/agent-dashboard" <<'PYTHON'
from pathlib import Path
import sqlite3, sys
for path in Path(sys.argv[1]).glob("rooms/*/project.sqlite3"):
    with sqlite3.connect(path) as db:
        print(path.parent.name, db.execute("SELECT role,state,task,summary FROM work").fetchall())
PYTHON
  return 1
}
run_check smoke-ok
grep -q "Smoke saved" "$root/test project/previews/report.md"
if [[ -n ${DBUS_SESSION_BUS_ADDRESS:-} ]]; then
  timeout 6 src-tauri/target/debug/dashboard-smoke
  sleep .5
  kill -0 "$app"
  echo 'Repeat launch preserved the original dashboard process'
fi
python3 - "$root/ime-input" <<'PYTHON'
from pathlib import Path
import sys
actual = Path(sys.argv[1]).read_text()
expected = "我想要我想要a貼上"
assert actual == expected, f"Terminal forwarded {actual!r}, expected {expected!r}"
print("Terminal IME preedit, repeated commits, cancellation and paste passed")
PYTHON
test "$(git -C "$root/test project" branch --show-current)" = main
test "$(git -C "$root/test project-review" branch --show-current)" = review
test "$(git -C "$root/test project" log -3 --format=%s)" = $'Smoke commit\nAdd Claude fixture edited\nAdd Codex fixture edited'
test ! -e "$root/test project/isolated.txt"
test "$(cat "$root/claude-room-launch")" = $'new\nresume\nresume\nnew\nresume'
test "$(find "$root/data/agent-dashboard/rooms/1/worktrees" -name isolated.txt | wc -l)" -eq 2
if grep -Fq notes-hook "$root/codex-args"; then exit 29; fi
grep -Fxq fixture-visible "$root/codex-args"
grep -Fq 'model_reasoning_effort="high"' "$root/codex-args"
grep -Fq 'Fixture output from project' "$root/codex-args"
grep -Fq 'Fixture handoff' "$root/codex-args"
for note in MEMORY STATUS DECISIONS; do test -f "$root/test project/.agent-dashboard/$note.md"; done
before=$(tmux -L claude-dashboard list-panes -a -F '#{pane_pid}' | sort)
kill "$app"
wait "$app" || true
unset app
sleep 1
run_check restart-ok
test "$before" = "$(tmux -L claude-dashboard list-panes -a -F '#{pane_pid}' | sort)"
echo 'Desktop smoke and workspace restart passed'
