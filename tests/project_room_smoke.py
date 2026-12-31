"""Exercise two real room MCP servers and their runners with isolated mock CLIs."""

import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "src-tauri/target/debug/claude-dashboard"
SCHEMA = (ROOT / "src-tauri/src/room/schema.sql").read_text()
PROFILE = {"provider": "codex", "model": "", "effort": ""}
GOAL = "Exercise the isolated project room"

MOCK = """#!/usr/bin/env python3
import json, os, pathlib, sys, time
if "--help" in sys.argv:
    print("--json --output-last-message")
    sys.exit(0)
assert "--output-schema" not in sys.argv
assert sys.argv[1] == "exec", sys.argv
assert all("notes-hook" not in arg for arg in sys.argv)
prompt = sys.stdin.read()
assert "LEGACY_MARKER" not in prompt
review = "handling one completed worker event" in prompt
model = sys.argv[sys.argv.index("--model") + 1]
if review:
    assert model == "gpt-6.3-astra"
elif '"role":"research"' in prompt:
    assert model == "gpt-6.1-terra"
elif '"role":"report"' in prompt or '"role":"simple"' in prompt:
    assert model == "gpt-6-luna"
else:
    assert model == "gpt-6.2-sol"
if '"base":"folder"' in prompt and not review:
    assert "--skip-git-repo-check" in sys.argv
    assert not pathlib.Path(".git").exists()
    assert pathlib.Path("dirty.txt").read_text() == "local user change"
    pathlib.Path("direct.txt").write_text("Folder mission")
    result = {"outcome":"completed","summary":"Updated live files","evidence":"direct.txt"}
elif '"role":"simple"' in prompt and not review:
    assert sys.argv[sys.argv.index("--sandbox") + 1] == "read-only"
    result = {"outcome":"completed","summary":"Short recap","evidence":"User notes"}
elif '"role":"research"' in prompt:
    assert sys.argv[sys.argv.index("--sandbox") + 1] == "read-only"
    if review:
        result = {"action": "follow_up", "summary": "Missing measurement",
                  "follow_up": {"role":"qa","task":"Run benchmark","risk":"routine","acceptance":"Measure"}}
    else:
        assert "Read existing evidence only" in prompt
        assert pathlib.Path("baseline.txt").read_text() == "committed baseline"
        result = {"outcome":"completed","summary":"Model identified","evidence":"baseline.txt"}
elif '"role":"report"' in prompt and not review:
    assert "local Markdown file" in prompt and "Lip model" in prompt
    assert sys.argv[sys.argv.index("--sandbox") + 1] == "workspace-write"
    pathlib.Path("report.md").write_text("# Lip model")
    result = {"outcome":"completed","summary":"Report ready","question":None,
              "evidence":{"report":"report.md","checks":[{"check":"sources","result":"reviewed"}]}}
elif review:
    result = {"action": "close", "summary": "Main reviewed mock evidence"}
else:
    time.sleep(0.6)
    assert (pathlib.Path.cwd() / ".git").is_file()
    assert pathlib.Path("baseline.txt").read_text() == "committed baseline"
    assert not pathlib.Path("dirty.txt").exists()
    pathlib.Path("fixture-output.txt").write_text(str(pathlib.Path.cwd()))
    result = {"outcome": "completed", "summary": "Mock worker completed",
              "evidence": "fixture-output.txt"}
final = sys.argv[sys.argv.index("--output-last-message") + 1]
if "broken response" in prompt and not review:
    print(json.dumps({"type":"thread.started","thread_id":"2a98d081-1234-41b9-8f54-3d5a85041042"}))
    print(json.dumps({"type":"item.started","item":{"type":"command_execution","command":"rg private"}}))
    pathlib.Path("link.md").symlink_to("report.md")
    pathlib.Path(final).write_text("broken response")
else:
    pathlib.Path(final).write_text(json.dumps(result))
print(json.dumps({"type": "item.completed", "item": {"role": "assistant", "text": "mock output"}}))
"""


CLAUDE_MOCK = """#!/usr/bin/env python3
import json, sys
if "--help" in sys.argv:
    print("--json-schema")
    sys.exit(0)
assert "--json-schema" in sys.argv
prompt = sys.stdin.read()
model = sys.argv[sys.argv.index("--model") + 1]
if "handling one completed worker event" in prompt:
    assert model == "opus"
    reply = {"action":"close","summary":"Opus reviewed the findings"}
else:
    assert model == "haiku"
    assert sys.argv[sys.argv.index("--permission-mode") + 1] == "plan"
    reply = {"outcome":"completed","summary":"Located baseline","evidence":"baseline.txt"}
print(json.dumps({"type":"result","result":json.dumps(reply),"total_cost_usd":0.001234}))
"""


def local_git(path, *args):
    subprocess.run(["git", "-C", path, *args], check=True, stdout=subprocess.DEVNULL)


class Room:
    def __init__(self, root, project, env):
        self.project = project
        self.path = root / f"project-{project}"
        self.path.mkdir()
        local_git(self.path, "init", "-q", "-b", "main")
        (self.path / "baseline.txt").write_text("committed baseline")
        local_git(self.path, "add", "baseline.txt")
        local_git(self.path, "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
                  "-c", "commit.gpgsign=false", "commit", "-qm", "Baseline")
        (self.path / "dirty.txt").write_text("local user change")
        directory = root / "rooms" / str(project)
        directory.mkdir(parents=True)
        self.db = directory / "project.sqlite3"
        self.auth = str(uuid.uuid4())
        with sqlite3.connect(self.db) as db:
            db.executescript(SCHEMA)
            db.execute("INSERT INTO room(id,session,mcp_token,main_profile) VALUES(1,?,?,?)",
                       (str(uuid.uuid4()), self.auth, json.dumps(PROFILE)))
        self.command = [BIN, "--dashboard-room-mcp", root, str(project), self.auth]
        self.env = env
        self.seq = 0
        self.process = None

    def start(self):
        self.seq = 0
        self.process = subprocess.Popen(self.command, env=self.env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        text=True, bufsize=1)
        initialize, length = self.request("initialize", {"protocolVersion": "2025-06-18"})
        assert initialize["serverInfo"]["name"] == "agent-dashboard-room"
        assert "role research" in initialize["instructions"]
        tools, _ = self.request("tools/list", {})
        delegate = next(t for t in tools["tools"] if t["name"] == "delegate")
        assert {"research", "report", "simple"} <= set(delegate["inputSchema"]["properties"]["role"]["enum"])
        assert "create a report for me" in initialize["instructions"]
        return len(initialize["instructions"].encode()), length

    def request(self, method, params):
        self.seq += 1
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.seq, "method": method, "params": params}) + "\n")
        self.process.stdin.flush()
        line = self.process.stdout.readline()
        reply = json.loads(line)
        assert reply["id"] == self.seq, reply
        return reply["result"], len(line.encode())

    def verified(self, name, args, error=False):
        # Simulate the trusted hook independently of MCP for worker-chain fixtures.
        auth = args["user_authorization"]
        with sqlite3.connect(self.db) as db:
            db.execute("INSERT OR REPLACE INTO main_prompt SELECT 1,session,?,? FROM room",
                       (auth["turn"], auth["quote"]))
        return self.tool(name, args, error)

    def tool(self, name, args=None, error=False):
        result, _ = self.request("tools/call", {"name": name, "arguments": args or {}})
        assert result["isError"] == error, result
        return result["content"][0]["text"] if error else json.loads(result["content"][0]["text"])

    def stop(self):
        if self.process:
            self.process.stdin.close()
            assert self.process.wait(timeout=5) == 0
            self.process = None


def wait_until(read, accept, timeout=15):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        info = read()
        if accept(info):
            return info
        time.sleep(0.05)
    raise AssertionError(f"Timed out, last response {info!r}")


def main():
    with tempfile.TemporaryDirectory(prefix="dashboard-project-rooms-") as temp:
        root = Path(temp)
        mocks = root / "bin"
        mocks.mkdir()
        (mocks / "codex").write_text(MOCK)
        (mocks / "codex").chmod(0o700)
        (mocks / "claude").write_text(CLAUDE_MOCK)
        (mocks / "claude").chmod(0o700)
        env = {**os.environ, "PATH": f"{mocks}:{os.environ['PATH']}"}
        alpha, beta, plain = [Room(root, number, env) for number in (1, 2, 3)]
        (plain.path / ".git").rename(root / "unused-git")
        (root / "board.json").write_text(json.dumps({
            "next": 3, "projects": [{"id": w.project, "path": str(w.path), "profile": PROFILE,
                "memory": True, "auto": False, "routine": False, "report": ""} for w in (alpha, beta, plain)],
            "jobs": [], "interval": 0, "checked": 0,
        }))
        try:
            # Replace the executable while its MCP server is live, as a dev rebuild does.
            installed = mocks / "dashboard"
            shutil.copy2(BIN, installed)
            beta.command[0] = installed
            sizes = [alpha.start(), beta.start()]
            installed.unlink()
            installed.symlink_to(BIN)
            assert os.readlink(f"/proc/{beta.process.pid}/exe").endswith(" (deleted)")
            assert sizes[0] == sizes[1]
            for own, other in [(alpha, beta), (beta, alpha)]:
                status = own.tool("project_status")
                assert status["project"] == own.project
                assert status["automation"]["mode"] == "chat"
                assert str(other.path) not in json.dumps(status)
                own.tool("project_status", {"project": other.project}, error=True)
                own.tool("delegate", {"project": other.project, "task": "cross-project"}, error=True)
            memory = alpha.tool("memory_write", {"title": "Alpha memory marker", "kind": "finding",
                "body": "Evidence from alpha", "evidence": "Functional smoke"})
            assert alpha.tool("memory_query", {"id": memory["id"]})["status"] == "proposed"
            assert not beta.tool("memory_query", {"query": "Alpha memory marker"})
            with sqlite3.connect(alpha.db) as db:
                db.execute("UPDATE room_automation SET chain_limit=2")
            assignment = {"role": "coding", "risk": "routine", "task": "Create one test file",
                          "acceptance": "Write fixture-output.txt"}
            pending = alpha.tool("delegate", assignment)
            assert pending["state"] == "approval" and pending["unverified"] == 1
            authorization = {"quote": "開始做", "scope": GOAL, "turn": "go-ahead-one"}
            assignment["user_authorization"] = authorization
            first = alpha.verified("delegate", assignment)
            second = alpha.verified("delegate", {**assignment, "task": "Create the second test file"})
            assert first["state"] == second["state"] == "queued"
            duplicate = alpha.verified("delegate", assignment)
            assert duplicate["id"] == first["id"] and duplicate["reused"]
            alias = alpha.verified("delegate", {**assignment,
                "user_authorization": {**authorization, "turn": "duplicate-in-flight"}})
            assert alias["id"] == first["id"] and alias["reused"]
            beta.tool("handoff_get", {"id": first["id"]}, error=True)
            wait_until(lambda: [alpha.tool("handoff_get", {"id": j["id"]})["state"] for j in (first, second)],
                       lambda states: states == ["running", "running"])
            alpha.stop()
            time.sleep(0.9)
            resumed, _ = alpha.start()
            assert sizes[0][0] < resumed < 3400
            progress = alpha.tool("project_progress")
            assert {row["id"] for row in progress["tasks"]} == {first["id"], second["id"], pending["id"]}
            assert "fixture-output.txt" not in json.dumps(progress["memory"])
            assert not beta.tool("project_progress")["tasks"]
            for job in (first, second):
                read = lambda: alpha.tool("handoff_get", {"id": job["id"]})
                result = wait_until(read, lambda data: data["state"] == "completed")
                assert result["excludes_changes"] == 1
                assert "Main reviewed mock evidence" in result["summary"]
                assert result["evidence"] == "fixture-output.txt"
            directories = sorted((root / "rooms/1/worktrees").glob("*/fixture-output.txt"))
            assert len(directories) == 2 and directories[0].read_text() != directories[1].read_text()
            assert not (alpha.path / "fixture-output.txt").exists()
            assert not (beta.path / "fixture-output.txt").exists()
            assert alpha.tool("project_status")["automation"]["legacy_remaining"] == 0
            alpha.verified("delegate", {**assignment, "task": "One step beyond the limit"}, error=True)
            later = alpha.verified("delegate", {**assignment,
                "user_authorization": {**authorization, "turn": "fresh-go-ahead"}})
            assert later["id"] != first["id"] and later["state"] == "queued"
            wait_until(lambda: alpha.tool("handoff_get", {"id": later["id"]}),
                       lambda data: data["state"] == "completed")
            assert alpha.verified("delegate", {**assignment, "risk": "human", "task": "Product choice",
                "user_authorization": {"turn": "human-risk", "quote": "開始做", "scope": "Product choice"}})["state"] == "approval"
            simple = beta.verified("delegate", {"role":"simple","risk":"routine",
                "task":"Summarize the supplied notes", "acceptance":"One line",
                "user_authorization":{"quote":"Summarize my notes","scope":"Recap","turn":"simple-1"}})
            recap = wait_until(lambda: beta.tool("handoff_get", {"id":simple["id"]}),
                               lambda data: data["state"] == "completed")
            assert "Short recap" in recap["summary"]
            report = beta.verified("delegate", {"role":"report", "risk":"routine",
                "task":"Lip model report from recorded results", "acceptance":"Write report.md",
                "user_authorization":{"quote":"create a report for me","scope":"Lip model report","turn":"report-1"}})
            assert report["state"] == "queued"
            done = wait_until(lambda: beta.tool("handoff_get", {"id": report["id"]}),
                              lambda data: data["state"] == "completed")
            assert json.loads(done["evidence"])["report"] == "report.md"
            assert (root / "rooms/2/worktrees" / report["id"] / "report.md").read_text() == "# Lip model"
            assert not (beta.path / "report.md").exists()
            print("Report delegation after executable replacement passed.")
            broken = beta.verified("delegate", {"role":"report","risk":"routine",
                "task":"Lip model weekly report with broken response","acceptance":"Create report.md",
                "user_authorization":{"quote":"create a weekly report","scope":"Lip model report","turn":"report-2"}})
            inspect = lambda: beta.tool("handoff_get", {"id":broken["id"]})
            failed = wait_until(inspect, lambda data: data["state"] == "failed")
            assert "invalid structured output" in failed["summary"], failed["summary"]
            assert any(row["id"] == broken["id"] and row["state"] == "failed"
                       for row in beta.tool("project_progress")["tasks"])
            assert failed["activity"]["steps"][0]["label"] == "Run · rg"
            assert failed["recovery"]["files"] == ["report.md"] and not failed["recovery"]["verified"]
            recovered = Path(failed["recovery"]["worktree"]) / "report.md"
            assert recovered.read_text() == "# Lip model"
            recovered.unlink()
            assert "recovery" not in inspect()
            assert not (beta.path / "report.md").exists()
            print("Unverified report recovery and Codex tool activity passed.")
            query = "list the lips models name, feature points, infer time, ram usage, NPU usage"
            research = {"role": "research", "risk": "routine", "task": query,
                        "acceptance": "Report measured figures and missing data"}
            assert beta.tool("delegate", research)["state"] == "approval"
            research["user_authorization"] = {"quote": query, "scope": "Inspect existing evidence", "turn": "research-1"}
            job = beta.verified("delegate", research)
            assert job["state"] == "queued"
            result = wait_until(lambda: beta.tool("handoff_get", {"id": job["id"]}),
                                lambda data: data["state"] == "decision")
            assert result["evidence"] == "baseline.txt"
            assert len(beta.tool("project_status")["recent"]) == 5
            print("Direct research request, read-only worker and blocked automatic benchmark passed.")
            plain.start()
            assert plain.tool("project_status")["workspace"] == {"mode":"folder","git_dir":""}
            direct = plain.verified("delegate", {"role":"coding","risk":"routine","task":"Write direct.txt",
                "acceptance":"Check direct.txt","user_authorization":{"quote":"Write direct.txt",
                "scope":"Folder edit","turn":"folder-1"}})
            finished = wait_until(lambda: plain.tool("handoff_get", {"id":direct["id"]}),
                                  lambda row: row["state"] == "completed")
            assert finished["base"] == "folder"
            assert (plain.path / "direct.txt").read_text() == "Folder mission"
            assert not (plain.path / ".git").exists()
            assert not (root / "rooms/3/worktrees").exists()
            print("Folder mission with live files, no Git and no copied tree passed.")
            claude = {"provider":"claude","model":"","effort":""}
            (root / "worker-profile.json").write_text(json.dumps(claude))
            with sqlite3.connect(alpha.db) as db:
                db.execute("UPDATE room SET main_profile=?", (json.dumps({**claude, "model":"sonnet"}),))
            lookup = alpha.verified("delegate", {"role":"research","risk":"routine","task":"Find the baseline",
                "acceptance":"Give its path","user_authorization":{"quote":"Find the baseline",
                "turn":"find-baseline","scope":"Locate baseline"}})
            assert json.loads(lookup["profile"])["model"] == "haiku"
            checked = wait_until(lambda: alpha.tool("handoff_get", {"id":lookup["id"]}),
                                 lambda row: row["state"] == "completed")
            assert "Opus reviewed" in checked["summary"]
            with sqlite3.connect(alpha.db) as db:
                assert db.execute("SELECT sum(micros) FROM mission_calls WHERE work=?", (lookup["id"],)).fetchone()[0] == 2468
                assert db.execute("SELECT count(micros) FROM mission_calls WHERE provider='codex'").fetchone()[0] == 0
                assert db.execute((ROOT / "src-tauri/src/room/reliability.sql").read_text()).fetchall()
            print("Claude lookup and Main review model selection passed.")
            print(f"Main startup guide {sizes[0][0]} bytes. MCP initialize JSON line {sizes[0][1]} bytes.")
            print("Cross-project MCP scope, concurrent isolated workers, automatic Main review and budget persistence passed.")
        finally:
            alpha.stop()
            beta.stop()
            if plain.process: plain.stop()


if __name__ == "__main__":
    main()
