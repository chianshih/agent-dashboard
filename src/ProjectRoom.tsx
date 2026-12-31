import { Fragment, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectPage } from "./Management";
import type { Profile } from "./Agents";

type ToolStep = { label: string; created: number };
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
  can_resume?: boolean;
  warnings?: string[];
  applied?: boolean;
  can_apply?: boolean;
  unapplied?: boolean;
  changed_files?: number;
  workspace_bytes?: number;
  workspace_capped?: boolean;
  discarded?: boolean;
  apply_error?: string;
  unfinished_apply?: boolean;
  ignored_files?: number;
  activity?: { count: number; steps: ToolStep[] };
  recovery?: {
    count: number;
    files: string[];
    verified: false;
    worktree: string;
  };
  recovery_error?: string;
  native_model?: string;
  events?: { kind: string; created: number }[];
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
  workspace: { mode: "git" | "folder"; git_dir: string };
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

export const diskSize = (bytes = 0, capped?: boolean) =>
  (capped ? "at least " : "") + (bytes / 1048576).toFixed(1) + " MB";

export function WorkspaceWarnings({ list }: { list?: string[] }) {
  if (!list?.length) return null;
  return (
    <div>
      <small>Not in this mission’s workspace</small>
      <ul>
        {list.map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
    </div>
  );
}

export const ignoredNotice = (count?: number) =>
  count
    ? `${count > 1000 ? "More than 1000" : count} ignored ${count === 1 ? "file" : "files"}, such as build output or reports saved in ignored folders, will also be deleted.`
    : "";

export const activeStates = new Set([
  "queued",
  "running",
  "review_queued",
  "reviewing",
]);
const pendingStates = new Set(["approval", "decision"]);
export const stateName = (value: string) => value.replaceAll("_", " ");
const folderName = (path: string) =>
  path.split("/").filter(Boolean).at(-1) ?? path;

export function workerName(worker: WorkerTab) {
  return (
    folderName(worker.path) +
    " · " +
    (worker.role === "qa" ? "QA" : worker.role)
  );
}

type Progress = {
  tasks: (Pick<Handoff, "id" | "role" | "state" | "updated"> & {
    title: string;
  })[];
  memory: (Memory & { excerpt: string; created: number })[];
  unverified_status_note?: string;
};

function SharedProgress({ project }: { project: number }) {
  const [data, setData] = useState<Progress>();
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    let timer = 0;
    async function load() {
      try {
        const result = await room<Progress>(project, "progress");
        if (live) {
          setData(result);
          setError("");
        }
      } catch (e) {
        if (live) setError(String(e));
      } finally {
        if (live) timer = window.setTimeout(load, 5000);
      }
    }
    void load();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [project]);
  return (
    <div className="sharedProgress">
      <h3>Shared progress · Claude &amp; Codex</h3>
      <small>
        Available to Main, mission agents and project tabs through
        project_progress. Proposed notes need verification.
      </small>
      {error ? (
        <p role="alert">{error}</p>
      ) : (
        data && (
          <>
            {data.tasks.map((task) => (
              <div key={task.id} className="row roomItem">
                <b>{task.role}</b>
                <span title={task.title}>{task.title}</span>
                <small>{stateName(task.state)}</small>
              </div>
            ))}
            {data.memory.map((entry) => (
              <article key={entry.id}>
                <small>
                  #{entry.id} · {entry.kind} · {entry.status} · {entry.author} ·{" "}
                  {new Date(entry.created * 1000).toLocaleString()}
                </small>
                <div>{entry.excerpt}</div>
              </article>
            ))}
            {data.unverified_status_note && (
              <article>
                <small>STATUS.md · Unverified</small>
                <div>{data.unverified_status_note}</div>
              </article>
            )}
            {!data.tasks.length &&
              !data.memory.length &&
              !data.unverified_status_note && <p>No shared progress yet.</p>}
          </>
        )
      )}
    </div>
  );
}

type Draft = { mode: "new" } | { mode: "edit" | "copy"; job: Handoff };

export function MissionEditor({
  draft,
  save,
  cancel,
}: {
  draft: Draft;
  save: (action: string, args: object) => Promise<void>;
  cancel: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const job = draft.mode === "new" ? undefined : draft.job;
  const editing = draft.mode === "edit";
  const [role, setRole] = useState(job?.role ?? "research");
  const [task, setTask] = useState(job?.task ?? "");
  const [checks, setChecks] = useState(job?.acceptance ?? "");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const source = role === "review" || role === "qa" ? job?.source : undefined;
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  return (
    <dialog
      className="missionEditor"
      ref={dialog}
      aria-label="Mission editor"
      onCancel={(e) => {
        e.preventDefault();
        if (!saving) cancel();
      }}
    >
      <h2>{editing ? "Edit mission" : job ? "Edit a copy" : "New mission"}</h2>
      <p>
        {editing
          ? "Save the revised instructions, then approve when ready."
          : "Saving adds a mission to Awaiting approval. No agent starts until you approve."}
      </p>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          setSaving(true);
          try {
            await save(editing ? "edit_mission" : "create_mission", {
              role,
              task,
              acceptance: checks,
              source,
              ...(editing && job
                ? {
                    id: job.id,
                    original_task: job.task,
                    original_acceptance: job.acceptance,
                  }
                : {}),
            });
            cancel();
          } catch (err) {
            setError(String(err));
            setSaving(false);
          }
        }}
      >
        <label>
          Agent role
          <select
            disabled={editing}
            value={role}
            onChange={(e) => setRole(e.target.value)}
          >
            <option value="research">Research</option>
            <option value="coding">Coding</option>
            <option value="review">Review</option>
            <option value="qa">QA</option>
            <option value="report">Report</option>
            <option value="simple">Simple task</option>
          </select>
        </label>
        {source && <small>Uses coding result {source.slice(0, 8)}</small>}
        <label>
          Instructions
          <textarea
            required
            autoFocus
            rows={5}
            maxLength={4096}
            value={task}
            placeholder="What should the agent do?"
            onChange={(e) => setTask(e.target.value)}
          />
        </label>
        <label>
          Acceptance checks
          <textarea
            required
            rows={3}
            maxLength={1024}
            value={checks}
            placeholder="How should Main verify the result?"
            onChange={(e) => setChecks(e.target.value)}
          />
        </label>
        {error && <p role="alert">{error}</p>}
        <div className="row">
          <button type="button" disabled={saving} onClick={cancel}>
            Cancel
          </button>
          <button
            className="primary"
            disabled={saving || !task.trim() || !checks.trim()}
          >
            {editing ? "Save changes" : "Save for approval"}
          </button>
        </div>
      </form>
    </dialog>
  );
}

export function ProjectRoom({
  view,
  page,
  visible,
  change,
  selectWorker,
}: {
  page: ProjectPage;
  visible: boolean;
  view: RoomView;
  change: (id: number, action: string, args: object) => Promise<void>;
  selectWorker: (worker: WorkerTab) => void;
}) {
  const [draft, setDraft] = useState<Draft>();
  const [workspace, setWorkspace] = useState(view.workspace.mode);
  const [gitDir, setGitDir] = useState(view.workspace.git_dir);
  useEffect(() => {
    setWorkspace(view.workspace.mode);
    setGitDir(view.workspace.git_dir);
  }, [view.workspace.mode, view.workspace.git_dir]);
  async function pickGit() {
    try {
      const path = await invoke<string | null>("choose_project");
      if (path) setGitDir(path);
    } catch (e) {
      setError(String(e));
    }
  }
  const [mode, setMode] = useState(view.settings.mode);
  const [count, setCount] = useState(view.settings.chain_limit);
  const [useOverride, setOverride] = useState(!!view.settings.worker_override);
  const [workerProfile, setWorkerProfile] = useState(view.worker_profile);
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [history, setHistory] = useState<Handoff[]>([]);
  const [memory, setMemory] = useState<Memory>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [archiving, setArchiving] = useState<{ job: Handoff; remove: boolean }>();
  const [size, setSize] = useState("");
  useEffect(() => {
    if (!visible || page !== "Workspace") return;
    let live = true;
    room<{ bytes: number; capped: boolean }>(view.project, "workspace_size").then(
      (total) => live && setSize(diskSize(total.bytes, total.capped)),
      () => live && setSize(""),
    );
    return () => {
      live = false;
    };
  }, [view.project, page, visible]);

  // A mission that still has a worktree asks whether to delete it too.
  async function archive(job: Handoff) {
    if (job.base && job.base !== "folder") {
      setBusy(true);
      try {
        const detail = await room<Handoff>(view.project, "job", { id: job.id });
        if (detail.workspace_bytes !== undefined) {
          setArchiving({ job: detail, remove: false });
          return;
        }
      } catch (e) {
        setError(String(e));
        return;
      } finally {
        setBusy(false);
      }
    }
    await act("archive", { id: job.id });
  }

  async function confirmArchive({ job, remove }: { job: Handoff; remove: boolean }) {
    if (remove) {
      setBusy(true);
      try {
        await change(view.project, "discard_workspace", {
          id: job.id,
          confirm_unapplied: !!job.unapplied,
        });
      } catch (e) {
        setError(String(e));
        return;
      } finally {
        setBusy(false);
      }
    }
    setArchiving(undefined);
    await act("archive", { id: job.id });
  }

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

  const approvals = view.jobs.filter((j) => j.state === "approval");
  const jobs = view.jobs.filter(
    (j) => j.role === "decision" || j.state === "decision",
  );
  const workers = view.jobs.filter(
    (j) => j.role !== "decision" && !pendingStates.has(j.state),
  );
  function openWorker(job: Handoff) {
    selectWorker({ ...job, project: view.project, path: view.path });
  }

  return (
    <section className="projectRoom" aria-label="Project room">
      {error && <p role="alert">{error}</p>}
      <div hidden={page !== "Workspace"} className="workspaceSettings">
        <label>
          Mission workspace
          <select
            value={workspace}
            onChange={(e) =>
              setWorkspace(e.target.value === "git" ? "git" : "folder")
            }
          >
            <option value="folder">Folder mode · direct edits</option>
            <option value="git">Git worktree · isolated edits</option>
          </select>
        </label>
        {workspace === "folder" ? (
          <p className="pending">
            Missions edit the project folder directly, without a backup. Git
            selection only affects views and reports.
          </p>
        ) : (
          <p>
            Missions work in an isolated copy of the selected repository’s last
            commit. Other folders and uncommitted changes are excluded.
          </p>
        )}
        <label>
          Git repository
          <input
            placeholder="Off · choose a repository or enter a relative path"
            value={gitDir}
            onChange={(e) => setGitDir(e.target.value)}
          />
        </label>
        <div className="row">
          <button onClick={pickGit}>Choose repo…</button>
          <button onClick={() => setGitDir(view.path)}>Use main folder</button>
          {workspace === "folder" && (
            <button onClick={() => setGitDir("")}>Git off</button>
          )}
          <button
            className="primary"
            disabled={
              busy ||
              (workspace === "git" && !gitDir) ||
              (workspace === view.workspace.mode &&
                gitDir === view.workspace.git_dir)
            }
            onClick={() =>
              act("workspace", { mode: workspace, git_dir: gitDir })
            }
          >
            Save workspace
          </button>
        </div>
        <small className="savedWorkspace">
          Saved ·{" "}
          {view.workspace.mode === "folder" ? "Folder mode" : "Git worktree"} ·{" "}
          {view.workspace.git_dir || "Git off"}
        </small>
        {size && <p>Mission workspaces on disk: {size}</p>}
      </div>
      <div hidden={page !== "Automation"}>
        <h3>Mission dispatch</h3>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void act("automation", {
              mode,
              chain_limit: count,
              worker_override: useOverride ? workerProfile : null,
            });
          }}
        >
          <label>
            Dispatch
            <select
              value={mode}
              onChange={(e) => setMode(e.target.value as typeof mode)}
            >
              <option value="chat">On direct request in chat</option>
              <option value="off">Require Dashboard review</option>
              {!!view.settings.goal && (
                <option value="limited">Keep saved legacy grant</option>
              )}
            </select>
          </label>
          <label>
            Handoffs per request
            <input
              type="number"
              min={1}
              max={12}
              value={count}
              required
              onChange={(e) => setCount(Number(e.target.value))}
            />
          </label>
          {mode === "limited" && (
            <p>
              Saved goal <b>{view.settings.goal}</b>
            </p>
          )}
          <label>
            <input
              type="checkbox"
              checked={useOverride}
              onChange={(e) => {
                if (e.target.checked) setWorkerProfile(view.worker_profile);
                setOverride(e.target.checked);
              }}
            />
            Override mission defaults for this project
          </label>
          {useOverride && (
            <>
              <label>
                Mission provider
                <select
                  value={workerProfile.provider}
                  onChange={(e) =>
                    setWorkerProfile({
                      provider: e.target.value as Profile["provider"],
                      model: "",
                      effort: "",
                    })
                  }
                >
                  <option value="claude">Claude Code</option>
                  <option value="codex">Codex</option>
                </select>
              </label>
              <label>
                Mission model ID
                <input
                  value={workerProfile.model}
                  maxLength={128}
                  placeholder="Auto by role"
                  onChange={(e) =>
                    setWorkerProfile({
                      ...workerProfile,
                      model: e.target.value,
                    })
                  }
                />
              </label>
              <label>
                Mission effort
                <select
                  value={workerProfile.effort}
                  onChange={(e) =>
                    setWorkerProfile({
                      ...workerProfile,
                      effort: e.target.value,
                    })
                  }
                >
                  <option value="">CLI default</option>
                  {["low", "medium", "high", "xhigh", "max"].map((effort) => (
                    <option key={effort}>{effort}</option>
                  ))}
                </select>
              </label>
            </>
          )}
          <button
            disabled={
              busy || !Number.isInteger(count) || count < 1 || count > 12
            }
          >
            Save automation settings
          </button>
        </form>
        <p>
          Limits and mission settings apply to new authorizations and handoffs.
          Active work can finish while dispatch is off.
        </p>
      </div>
      <div hidden={page !== "Missions"}>
        <div className="missionIntro">
          <div>
            <h2>Missions</h2>
            <small>Assign work, review requests and open results.</small>
          </div>
          <button onClick={() => setDraft({ mode: "new" })}>
            ＋ New mission
          </button>
        </div>
        <p className="workspaceSummary" title={view.workspace.git_dir}>
          {view.workspace.mode === "folder"
            ? "Folder mode · live edits"
            : "Git worktree · isolated edits"}{" "}
          ·{" "}
          {view.workspace.git_dir
            ? "Git / " + folderName(view.workspace.git_dir)
            : "Git off"}
        </p>
        <small>
          {view.settings.mode === "chat"
            ? "Main can start paid missions from chat. Missions created here always wait for approval."
            : view.settings.mode === "limited"
              ? `${view.settings.allowance} handoffs left on the saved legacy grant.`
              : "Missions wait for approval before running."}
        </small>
        {draft && (
          <MissionEditor
            draft={draft}
            cancel={() => setDraft(undefined)}
            save={async (action, args) => {
              await change(view.project, action, args);
              setError("");
            }}
          />
        )}
        {!!approvals.length && <h3>Awaiting approval · {approvals.length}</h3>}
        {approvals.map((job) => (
          <article className="assignment" key={job.id}>
            <b>
              {job.role === "qa" ? "QA" : job.role} ·{" "}
              {JSON.parse(job.profile).model ||
                JSON.parse(job.profile).provider}
            </b>
            <pre>{job.task}</pre>
            <small>Acceptance checks</small>
            <pre>{job.acceptance}</pre>
            <WorkspaceWarnings list={job.warnings} />
            {job.source && (
              <p>
                Source handoff <code>{job.source}</code>
              </p>
            )}
            <p>
              {job.risk === "human" ? "Human review requested" : "Routine"} ·
              Mission and Main review may use two paid calls.
            </p>
            <div className="row">
              <button
                disabled={busy}
                onClick={() => setDraft({ mode: "edit", job })}
              >
                Edit
              </button>
              <button
                disabled={busy}
                onClick={() => act("reject", { id: job.id })}
              >
                Reject
              </button>
              <button
                className="primary"
                disabled={busy}
                onClick={() => act("approve", { id: job.id })}
              >
                Approve &amp; run
              </button>
            </div>
          </article>
        ))}
        {!!jobs.length && <h3>Decisions</h3>}
        {jobs.map((job) => (
          <article className="assignment" key={job.id}>
            <div className="row">
              <b>{job.role}</b> <span>{stateName(job.state)}</span>
            </div>
            <pre>{job.task}</pre>
            {job.acceptance && <pre>{job.acceptance}</pre>}
            {job.summary && <pre>{job.summary}</pre>}
            {job.answer && <pre>{job.answer}</pre>}
            {job.source && (
              <p>
                Source handoff <code>{job.source}</code>
              </p>
            )}
            <div className="row">
              {job.state === "decision" && (
                <>
                  <input
                    aria-label="Decision answer"
                    placeholder="Record a decision"
                    value={answers[job.id] ?? ""}
                    onChange={(e) =>
                      setAnswers({ ...answers, [job.id]: e.target.value })
                    }
                  />
                  <button
                    disabled={busy || !answers[job.id]?.trim()}
                    onClick={() =>
                      act("answer", { id: job.id, answer: answers[job.id] })
                    }
                  >
                    Record answer
                  </button>
                </>
              )}
              {pendingStates.has(job.state) ? (
                <button
                  disabled={busy}
                  onClick={() => act("reject", { id: job.id })}
                >
                  Reject
                </button>
              ) : (
                <button
                  disabled={busy}
                  onClick={() => archive(job)}
                >
                  Archive
                </button>
              )}
            </div>
          </article>
        ))}
        <h3>Mission runs · {workers.length}</h3>
        {!!workers.length && (
          <small>
            Open a run for activity, files and chat. Edit a copy to change
            instructions for a new run.
          </small>
        )}
        {!workers.length && (
          <p>No runs yet. Approved missions will appear here.</p>
        )}
        {workers.map((job) => (
          <Fragment key={job.id}>
          <div className="missionEntry">
            <button onClick={() => openWorker(job)} title={job.task}>
              <b>{job.role === "qa" ? "QA" : job.role}</b>
              <small
                className={
                  activeStates.has(job.state)
                    ? "live"
                    : ["failed", "blocked"].includes(job.state)
                      ? "pending"
                      : ""
                }
              >
                {stateName(job.state)}
              </small>
              <span>{job.task}</span>
            </button>
            <button onClick={() => setDraft({ mode: "copy", job })}>
              Edit a copy
            </button>
            {!activeStates.has(job.state) && (
              <button
                disabled={busy}
                onClick={() => archive(job)}
              >
                Archive
              </button>
            )}
          </div>
          {archiving?.job.id === job.id && (
            <div className="row">
              <label>
                <input
                  type="checkbox"
                  checked={archiving.remove}
                  onChange={(e) => setArchiving({ ...archiving, remove: e.target.checked })}
                />
                Also delete its workspace ({diskSize(archiving.job.workspace_bytes, archiving.job.workspace_capped)}).{" "}
                {ignoredNotice(archiving.job.ignored_files)}
              </label>
              {archiving.job.unapplied && (
                <span className="pending">It has changes not applied to the project; deleting loses them.</span>
              )}
              <button onClick={() => setArchiving(undefined)}>Cancel</button>
              <button disabled={busy} onClick={() => confirmArchive(archiving)}>
                Archive mission
              </button>
            </div>
          )}
          </Fragment>
        ))}
        {view.archived > 0 && (
          <details
            onToggle={(e) => {
              if (e.currentTarget.open)
                void room<Handoff[]>(view.project, "history").then(
                  setHistory,
                  (err) => setError(String(err)),
                );
            }}
          >
            <summary>Archived handoffs · {view.archived}</summary>
            {history.map((job) => (
              <div className="row roomItem" key={job.id}>
                {job.role !== "decision" && (
                  <button onClick={() => openWorker(job)}>{job.role}</button>
                )}
                <span title={job.task}>{job.task}</span>
                <button
                  disabled={busy}
                  onClick={() => act("restore", { id: job.id })}
                >
                  Restore
                </button>
              </div>
            ))}
          </details>
        )}
      </div>
      <div hidden={page !== "Memory"}>
        {visible && page === "Memory" && (
          <SharedProgress key={view.project} project={view.project} />
        )}
        {!!view.memory.length && (
          <details>
            <summary>Recent project memory · {view.memory.length}</summary>
            {view.memory.map((entry) => (
              <div className="row roomItem" key={entry.id}>
                <button
                  onClick={() =>
                    room<Memory>(view.project, "memory", { id: entry.id }).then(
                      setMemory,
                      (err) => setError(String(err)),
                    )
                  }
                >
                  #{entry.id} · {entry.kind}
                </button>
                <span title={entry.title}>{entry.title}</span>
                <small>
                  {entry.status} · {entry.author}
                </small>
              </div>
            ))}
            {memory && (
              <article className="assignment">
                <b>{memory.title}</b>
                <pre>{memory.body}</pre>
                <pre>{memory.evidence}</pre>
                <small>
                  {memory.author} · {memory.run}
                </small>
                {view.memory.find((entry) => entry.id === memory.id)?.status ===
                  "proposed" && (
                  <div className="row">
                    <button
                      disabled={busy}
                      onClick={() => act("verify", { id: memory.id })}
                    >
                      Mark verified
                    </button>
                    <button
                      disabled={busy}
                      onClick={() => act("reject_memory", { id: memory.id })}
                    >
                      Reject memory
                    </button>
                  </div>
                )}
              </article>
            )}
          </details>
        )}
      </div>
    </section>
  );
}
