import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Profile } from "./Agents";

type ToolStep = {label: string; created: number};
export type WorkerTab = {
  id: string;
  project: number;
  path: string;
  role: string;
  state: string;
  task: string;
  parent: string;
  profile: string;
  created: number;
  updated: number;
  preview?: string;
  latest?: ToolStep;
  step_count?: number;
};
export type Handoff = WorkerTab & {
  chat_error?: string;
  activity?: {count: number; steps: ToolStep[]};
  recovery?: {count: number; files: string[]; verified: false; worktree: string};
  recovery_error?: string;
  native_model?: string;
  events?: {kind: string; created: number}[];
  acceptance: string;
  risk: string;
  base: string;
  excludes_changes: number;
  source: string;
  outcome: string;
  evidence: string;
  summary: string;
  answer: string;
  worktree?: string;
  log?: string;
};
type Memory = {
  id: number;
  kind: string;
  title: string;
  status: string;
  author: string;
  run: string;
  body?: string;
  evidence?: string;
};
export type RoomView = {
  project: number;
  path: string;
  settings: {
    session: string;
    main_profile: string;
    mode: "chat" | "off" | "limited";
    chain_limit: number;
    worker_override: string;
    allowance: number;
    goal: string;
  };
  worker_profile: Profile;
  jobs: Handoff[];
  memory: Memory[];
  archived: number;
};

export function room<T>(project: number, action: string, args: object = {}) {
  return invoke<T>("project_room", { project, action, args });
}

export const activeStates = new Set(["queued", "running", "review_queued", "reviewing"]);
const pendingStates = new Set(["approval", "decision"]);
export const stateName = (value: string) => value.replaceAll("_", " ");
const folderName = (path: string) => path.split("/").filter(Boolean).at(-1) ?? path;

export function workerName(worker: WorkerTab) {
  return folderName(worker.path) + " · " + (worker.role === "qa" ? "QA" : worker.role);
}


type Progress = {
  tasks: (Pick<Handoff, "id" | "role" | "state" | "updated"> & {title: string})[];
  memory: (Memory & {excerpt: string; created: number})[];
  unverified_status_note?: string;
};

function SharedProgress({project}: {project: number}) {
  const [open, setOpen] = useState(false);
  const [data, setData] = useState<Progress>();
  const [error, setError] = useState("");
  useEffect(() => {
    if (!open) return;
    let live = true;
    let timer = 0;
    async function load() {
      try {
        const result = await room<Progress>(project, "progress");
        if (live) { setData(result); setError(""); }
      } catch (e) {
        if (live) setError(String(e));
      } finally {
        if (live) timer = window.setTimeout(load, 5000);
      }
    }
    void load();
    return () => { live = false; clearTimeout(timer); };
  }, [open, project]);
  return <details className="sharedProgress" onToggle={e => setOpen(e.currentTarget.open)}>
    <summary>Shared progress · Claude &amp; Codex</summary>
    <small>Available to Main, mission agents and project tabs through project_progress. Proposed notes need verification.</small>
    {error ? <p role="alert">{error}</p> : data && <>
      {data.tasks.map(task => <div key={task.id} className="row roomItem">
        <b>{task.role}</b><span title={task.title}>{task.title}</span><small>{stateName(task.state)}</small>
      </div>)}
      {data.memory.map(entry => <article key={entry.id}>
        <small>#{entry.id} · {entry.kind} · {entry.status} · {entry.author} · {new Date(entry.created * 1000).toLocaleString()}</small>
        <div>{entry.excerpt}</div>
      </article>)}
      {data.unverified_status_note && <article><small>STATUS.md · Unverified</small>
        <div>{data.unverified_status_note}</div></article>}
      {!data.tasks.length && !data.memory.length && !data.unverified_status_note && <p>No shared progress yet.</p>}
    </>}
  </details>;
}

export function ProjectRoom({
  view,
  change,
  selectWorker,
}: {
  view: RoomView;
  change: (id: number, action: string, args: object) => Promise<void>;
  selectWorker: (worker: WorkerTab) => void;
}) {
  const [mode, setMode] = useState(view.settings.mode);
  const [count, setCount] = useState(view.settings.chain_limit);
  const [useOverride, setOverride] = useState(!!view.settings.worker_override);
  const [workerProfile, setWorkerProfile] = useState(view.worker_profile);
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [history, setHistory] = useState<Handoff[]>([]);
  const [memory, setMemory] = useState<Memory>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function act(action: string, args: object) {
    setBusy(true);
    try {
      await change(view.project, action, args);
      setError("");
      if (history.length) setHistory(await room(view.project, "history"));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const jobs = view.jobs.filter((j) => j.role === "decision" || pendingStates.has(j.state));
  const workers = view.jobs.filter((j) => j.role !== "decision" && !pendingStates.has(j.state));
  function openWorker(job: Handoff) {
    selectWorker({ ...job, project: view.project, path: view.path });
  }

  return (
    <section className="projectRoom" aria-label="Project room">
      <small>
        {view.settings.mode === "chat"
          ? "Direct requests can start paid mission agents, including read-only research."
          : view.settings.mode === "limited"
            ? `${view.settings.allowance} handoffs left on the saved legacy grant.`
            : "Mission handoffs wait for Dashboard review."}
      </small>
      <details>
        <summary>Advanced automation</summary>
        <form onSubmit={(e) => {
          e.preventDefault();
          void act("automation", { mode, chain_limit: count, worker_override: useOverride ? workerProfile : null });
        }}>
          <label>
            Dispatch
            <select value={mode} onChange={(e) => setMode(e.target.value as typeof mode)}>
              <option value="chat">On direct request in chat</option>
              <option value="off">Require Dashboard review</option>
              {!!view.settings.goal && <option value="limited">Keep saved legacy grant</option>}
            </select>
          </label>
          <label>
            Handoffs per request
            <input type="number" min={1} max={12} value={count} required
              onChange={(e) => setCount(Number(e.target.value))} />
          </label>
          {mode === "limited" && <p>Saved goal <b>{view.settings.goal}</b></p>}
          <label>
            <input type="checkbox" checked={useOverride} onChange={(e) => {
              if (e.target.checked) setWorkerProfile(view.worker_profile);
              setOverride(e.target.checked);
            }} />
            Override mission defaults for this project
          </label>
          {useOverride && (
            <>
              <label>
                Mission provider
                <select value={workerProfile.provider} onChange={(e) => setWorkerProfile({
                  provider: e.target.value as Profile["provider"], model: "", effort: "",
                })}>
                  <option value="claude">Claude Code</option>
                  <option value="codex">Codex</option>
                </select>
              </label>
              <label>
                Mission model ID
                <input value={workerProfile.model} maxLength={128} placeholder="Auto by role"
                  onChange={(e) => setWorkerProfile({ ...workerProfile, model: e.target.value })} />
              </label>
              <label>
                Mission effort
                <select value={workerProfile.effort}
                  onChange={(e) => setWorkerProfile({ ...workerProfile, effort: e.target.value })}>
                  <option value="">CLI default</option>
                  {["low", "medium", "high", "xhigh", "max"].map((effort) => <option key={effort}>{effort}</option>)}
                </select>
              </label>
            </>
          )}
          <button disabled={busy || !Number.isInteger(count) || count < 1 || count > 12}>Save automation settings</button>
        </form>
        <p>Limits and mission settings apply to new authorizations and handoffs. Active work can finish while dispatch is off.</p>
      </details>
      {error && <p role="alert">{error}</p>}
      {jobs.map((job) => (
        <article className="assignment" key={job.id}>
          <div className="row"><b>{job.role}</b> <span>{stateName(job.state)}</span></div>
          <pre>{job.task}</pre>
          {job.acceptance && <pre>{job.acceptance}</pre>}
          {job.summary && <pre>{job.summary}</pre>}
          {job.answer && <pre>{job.answer}</pre>}
          {job.source && <p>Source handoff <code>{job.source}</code></p>}
          <div className="row">
            {job.state === "approval" && (
              <>
                <button className="primary" disabled={busy} onClick={() => act("approve", { id: job.id })}>Approve mission and Main review</button>
                <small>{job.risk === "human" ? "Human review requested" : "Routine"} · Up to two model calls</small>
              </>
            )}
            {job.state === "decision" && (
              <>
                <input aria-label="Decision answer" placeholder="Record a decision" value={answers[job.id] ?? ""}
                  onChange={(e) => setAnswers({ ...answers, [job.id]: e.target.value })} />
                <button disabled={busy || !answers[job.id]?.trim()}
                  onClick={() => act("answer", { id: job.id, answer: answers[job.id] })}>Record answer</button>
              </>
            )}
            {pendingStates.has(job.state)
              ? <button disabled={busy} onClick={() => act("reject", { id: job.id })}>Reject</button>
              : <button disabled={busy} onClick={() => act("archive", { id: job.id })}>Archive</button>}
          </div>
        </article>
      ))}
      <details open={workers.some((job) => activeStates.has(job.state))}>
        <summary>Mission agents · {workers.length}</summary>
        {workers.map((job) => (
          <div className="row roomItem" key={job.id}>
            <button onClick={() => openWorker(job)}>{job.role} · {stateName(job.state)}</button>
            <span title={job.task}>{job.task}</span>
            {!activeStates.has(job.state) && (
              <button disabled={busy} onClick={() => act("archive", { id: job.id })}>Archive</button>
            )}
          </div>
        ))}
      </details>
      {view.archived > 0 && (
        <details onToggle={(e) => {
          if (e.currentTarget.open) void room<Handoff[]>(view.project, "history")
            .then(setHistory, (err) => setError(String(err)));
        }}>
          <summary>Archived handoffs · {view.archived}</summary>
          {history.map((job) => (
            <div className="row roomItem" key={job.id}>
              {job.role !== "decision" && <button onClick={() => openWorker(job)}>{job.role}</button>}
              <span title={job.task}>{job.task}</span>
              <button disabled={busy} onClick={() => act("restore", { id: job.id })}>Restore</button>
            </div>
          ))}
        </details>
      )}
      <SharedProgress key={view.project} project={view.project}/>
      {!!view.memory.length && (
        <details>
          <summary>Recent project memory · {view.memory.length}</summary>
          {view.memory.map((entry) => (
            <div className="row roomItem" key={entry.id}>
              <button onClick={() => room<Memory>(view.project, "memory", { id: entry.id }).then(setMemory, (err) => setError(String(err)))}>
                #{entry.id} · {entry.kind}
              </button>
              <span title={entry.title}>{entry.title}</span>
              <small>{entry.status} · {entry.author}</small>
            </div>
          ))}
          {memory && (
            <article className="assignment">
              <b>{memory.title}</b>
              <pre>{memory.body}</pre>
              <pre>{memory.evidence}</pre>
              <small>{memory.author} · {memory.run}</small>
              {view.memory.find((entry) => entry.id === memory.id)?.status === "proposed" && (
                <div className="row">
                  <button disabled={busy} onClick={() => act("verify", { id: memory.id })}>Mark verified</button>
                  <button disabled={busy} onClick={() => act("reject_memory", { id: memory.id })}>Reject memory</button>
                </div>
              )}
            </article>
          )}
        </details>
      )}
    </section>
  );
}
