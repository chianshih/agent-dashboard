import { Review } from "./Review";
import { Files } from "./Files";
import { FolderActions } from "./Desk";
import { useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Profile } from "./Agents";
import type { Repo } from "./GitPanel";
import { MissionEditor, WorkspaceWarnings, activeStates, diskSize, ignoredNotice, room, stateName, workerName, type Handoff, type WorkerTab } from "./ProjectRoom";

const icons: Record<string, string> = {
  simple: "M5 5h14M5 12h14M5 19h8",
  coding: "M7 7l-5 5 5 5m10-10 5 5-5 5M14 4l-4 16",
  report: "M5 3h9l5 5v13H5z M14 3v6h5M9 13h6m-6 4h4",
  research: "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0zm-2 5 6 6",
  qa: "M4 12l5 5L20 6",
  review: "M4 4h16v13H9l-5 4z M8 10l3 3 5-5",
  chat: "M4 6l6 6-6 6m9-1h7",
};
function Icon({ kind }: { kind: string }) {
  return <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor"
    strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.8" aria-hidden="true">
    <path d={icons[kind] ?? icons.chat} />
  </svg>;
}

function profileOf(item: WorkerTab): Profile {
  return JSON.parse(item.profile);
}
function modelName(item: WorkerTab, observed?: string) {
  const { provider, model } = profileOf(item);
  const value = observed || model;
  if (!value) return provider === "claude" ? "Claude default" : "Codex default";
  const codex = value.match(/^gpt-([\d.]+)-(astra|sol|terra|luna)$/);
  if (codex) return codex[2][0].toUpperCase() + codex[2].slice(1) + " " + codex[1];
  return value.replace(/^claude-/, "").replace(/^(opus|sonnet|haiku)(?:-(\d+)-(\d+))?$/,
    (_, name, major, minor) => name[0].toUpperCase() + name.slice(1) + (major ? " " + major + "." + minor : ""));
}
function elapsed(item: WorkerTab) {
  if (!item.created) return "";
  const end = activeStates.has(item.state) ? Date.now() / 1000 : item.updated;
  const s = Math.max(0, Math.floor(end - item.created));
  if (s >= 3600) return Math.floor(s / 3600) + "h " + Math.floor(s % 3600 / 60) + "m";
  if (s === 0) return "<1s";
  return s >= 60 ? Math.floor(s / 60) + "m " + s % 60 + "s" : s + "s";
}
const clock = (s: number) => new Date(s * 1000).toLocaleTimeString([], {hour12:false});
function Status({ state }: { state: string }) {
  return <small className="missionStatus" data-state={state}><i />{stateName(state)}</small>;
}

export function WorkerTree({ items, selected, select, chatTab, contextMenu }: {
  items: WorkerTab[];
  selected?: string;
  select: (item: WorkerTab) => void;
  contextMenu: (event: React.MouseEvent, item: WorkerTab) => void;
  chatTab: (id: string) => ReactNode;
}) {
  const [folded, setFolded] = useState(false);
  const ids = new Set(items.map((item) => item.id));
  const selectedHere = selected && ids.has(selected) ? selected : undefined;
  useEffect(() => {
    if (selectedHere) setFolded(false);
  }, [selectedHere]);
  useEffect(() => {
    if (selectedHere && !folded) {
      document.querySelector('.workerItem[aria-pressed="true"]')?.scrollIntoView({block: "nearest"});
    }
  }, [selectedHere, folded]);
  const running = items.filter((item) => activeStates.has(item.state)).length;
  function branch(parent: string): ReactNode {
    const children = items.filter((item) => (ids.has(item.parent) ? item.parent : "") === parent);
    if (!children.length) return null;
    return (
      <ul className="workerTree" aria-label={parent ? "Follow-up missions" : "Delegated missions"}>
        {children.map((item) => (
          <li key={item.id}>
            <button onContextMenu={event => contextMenu(event, item)} className="workerItem" data-role={item.role}
              title={item.task + (item.preview ? "\n\n" + item.preview : "")}
              aria-pressed={selected === item.id} onClick={() => select(item)}>
              <span className="missionHeading">
                <Icon kind={item.role}/><b>{item.role}</b><Status state={item.state}/>
              </span>
              <span className="missionTask">{item.task}</span>
              {item.latest && <span className="missionLatest" title={clock(item.latest.created)}>
                #{item.step_count} · {item.latest.label}
              </span>}
              <span className="missionMeta"><span>{modelName(item)}</span><time>{elapsed(item)}</time></span>
            </button>
            {chatTab(item.id)}
            {branch(item.id)}
          </li>
        ))}
      </ul>
    );
  }
  if (!items.length) return null;
  return <>
    <button className="missionFold" aria-expanded={!folded} onClick={() => setFolded(!folded)}>
      <span>{folded ? "▸" : "▾"} Missions</span>
      <small>{running ? running + " active" : items.length}</small>
    </button>
    {!folded && branch("")}
  </>;
}

function ApplyMission({ work, project, reload, fail }: {
  work: Handoff; project: number; reload: () => void; fail: (message: string) => void;
}) {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState("");
  const count = work.changed_files ?? 0;
  const warning = note && <p role="alert">{note}</p>;
  // The pane shows an unfinished apply at the top.
  if (work.unfinished_apply) return null;
  // `unapplied` is false only while the project still holds the result.
  if (count && work.unapplied === false) return <><p>Applied to project</p>{warning}</>;
  if (!work.can_apply) return <>{work.apply_error && <p>{work.apply_error}</p>}{warning}</>;
  const label = work.applied ? "Apply again" : "Apply to project";
  async function apply() {
    setBusy(true);
    fail("");
    try {
      const result = await room<{ note?: string }>(project, "apply", { id: work.id });
      setNote(result.note ?? "");
      reload();
    } catch (e) {
      fail(String(e));
    }
    setBusy(false);
    setConfirming(false);
  }
  return <>
    {warning}
    {!confirming ? <button onClick={() => setConfirming(true)}>{label}</button> : <>
      <p>Apply {count} {count === 1 ? "file" : "files"} to the project? This changes the project’s working files without committing.
        {["failed", "interrupted", "review_failed", "blocked"].includes(work.state) && " These files are unverified."}</p>
      <div className="row">
        <button disabled={busy} onClick={() => setConfirming(false)}>Cancel</button>
        <button className="primary" disabled={busy} onClick={apply}>Apply {count} {count === 1 ? "file" : "files"}</button>
      </div>
    </>}
  </>;
}

function MissionFiles({ path, work, project, reload, fail, reply }: {
  reply?: (message:string)=>void;
  path: string; work: Handoff; project: number; reload: () => void; fail: (message: string) => void;
}) {
  const { state, id, recovery } = work;
  const [files, setFiles] = useState<Repo["files"]>();
  const [selected, setSelected] = useState<string>();
  const [patch, setPatch] = useState("");
  const [error, setError] = useState("");
  const [revision, refresh] = useState(0);
  useEffect(() => {
    let live = true;
    let timer = 0;
    setError("");
    room<Repo["files"]>(project, "changes", {id}).then((changes) => {
      if (live) setFiles(changes);
    }).catch((e) => { if (live) setError(String(e)); }).finally(() => {
      if (live && state === "running") timer = window.setTimeout(() => refresh((n) => n + 1), 5000);
    });
    return () => { live = false; clearTimeout(timer); };
  }, [id, project, state, revision]);
  useEffect(() => {
    if (!selected) return;
    let live = true;
    setPatch("Loading…");
    const file = files?.find((f) => f.file === selected);
    const staged = file?.work === " ";
    invoke<string>("git_diff", {path, file: selected, staged})
      .then((text) => {
        if (!live) return;
        setPatch(text);
      })
      .catch((e) => { if (live) setPatch(String(e)); });
    return () => { live = false; };
  }, [path, selected, files]);
  const recovered = new Set(recovery?.files);
  const visible = [...(files ?? [])].sort((a, b) => Number(recovered.has(b.file)) - Number(recovered.has(a.file)));
  return <div className="missionBox missionFiles">
    <div className="missionHeading"><h3>Worktree changes {files && " · " + files.length}</h3>
      <button onClick={() => {setSelected(undefined); refresh((n) => n + 1); reload();}}>Refresh</button>
    </div>
    {error ? <p role="alert">{error}</p> : !files ? <p>Checking files…</p> :
      !files.length ? <p>No uncommitted changes</p> :
      visible.slice(0, 100).map((file) => (
        <div key={file.file}>
          <button className="missionFile" aria-expanded={selected === file.file}
            onClick={() => setSelected(selected === file.file ? undefined : file.file)}>
            <Icon kind="report"/><span>{file.file}</span>
            <small>{recovered.has(file.file) ? "Recovered" : file.work === "?" ? "New" : (file.index + file.work).trim()} {selected === file.file ? "▾" : "▸"}</small>
          </button>
          {selected === file.file && <Review file={selected} text={patch} reply={reply}/>}
        </div>
      ))}
    {files && files.length > 100 && <small>Showing the first 100 files</small>}
    <ApplyMission work={work} project={project} reload={reload} fail={fail}/>
  </div>;
}

function Evidence({ text }: {text: string}) {
  let content = text;
  try { content = JSON.stringify(JSON.parse(text), null, 2); } catch { /* Plain text */ }
  return <details className="missionBox"><summary>Evidence</summary><pre>{content}</pre></details>;
}

export function WorkerPane({ worker, chat, review }: {
  review: () => void;
  worker: WorkerTab;
  chat: (profile: Profile, worktree: string, draft?:string) => void;
}) {
  const [revision, reload] = useState(0);
  const [copying, setCopying] = useState(false);
  const [work, setWork] = useState<Handoff>();
  const [error, setError] = useState("");
  const [starting, setStarting] = useState(false);
  const [discarding, setDiscarding] = useState(false);
  useEffect(() => {
    let disposed = false;
    let timer = 0;
    async function read() {
      try {
        const data = await room<Handoff>(worker.project, "job", { id: worker.id });
        if (disposed) return;
        setWork(data);
        setError("");
        if (activeStates.has(data.state)) timer = window.setTimeout(read, 900);
      } catch (e) {
        if (disposed) return;
        setError(String(e));
        timer = window.setTimeout(read, 2500);
      }
    }
    void read();
    return () => { disposed = true; clearTimeout(timer); };
  }, [worker.id, worker.project, worker.state, revision]);
  const active = work && activeStates.has(work.state);
  const stopped = work && ["failed", "interrupted", "review_failed", "blocked"].includes(work.state);
  // A saved worker result only needs Main's review again.
  const reviewOnly = work?.state === "review_failed" || (work?.state === "interrupted" && !!work.outcome);
  async function restart(action: "resume" | "retry") {
    setStarting(true);
    setError("");
    try {
      await room(worker.project, action, { id: worker.id });
      reload((n) => n + 1);
      if (action === "retry" && !reviewOnly) review();
    } catch (e) {
      setError(String(e));
    }
    setStarting(false);
  }
  async function discard() {
    setStarting(true);
    setError("");
    try {
      await room(worker.project, "discard_workspace", { id: worker.id, confirm_unapplied: !!work?.unapplied });
      reload((n) => n + 1);
    } catch (e) {
      setError(String(e));
    }
    setDiscarding(false);
    setStarting(false);
  }
  const [result, ...reviews] = (work?.summary ?? "").trim().split("\nMain review: ");
  const verdict = reviews.join("\nMain review: ");
  return (
    <section className="workerPane" aria-label={workerName(worker)}>
      {error && <p role="alert">{error}</p>}
      {!work ? !error && <p>Loading mission…</p> : <>
        <div className="missionBanner" data-role={worker.role}>
          <div className="missionIcon"><Icon kind={worker.role} /></div>
          <div className="missionTitle">
            <small>Mission · {worker.path.split("/").pop()} · {worker.id.slice(0, 8)}</small>
            <div className="missionHeading"><h2>{worker.role === "qa" ? "QA" : worker.role}</h2><Status state={work.state}/></div>
          </div>
          <div className="workerActions">
            {stopped && work.can_resume && <button disabled={starting} onClick={() => restart("resume")}
              title="Continue the same session in the same workspace">Resume</button>}
            {stopped && <button disabled={starting} onClick={() => restart("retry")}
              title={reviewOnly ? "Run Main's review of the saved result again" : "Start a new run of the same assignment"}>
              {reviewOnly ? "Retry review" : "Retry from scratch"}</button>}
            {work.worktree && !work.discarded && <Files root={work.worktree} source={{project:worker.project,mission:worker.id}} locked={active} changed={()=>reload(n=>n+1)}/>}
            {work.worktree && !work.discarded && <FolderActions path={work.worktree}/>}
            {active ? <small>Chat available after review</small> : work.chat_error ? (
              <small>{work.chat_error}</small>
            ) : work.worktree && (
              <button className="primary" onClick={() => chat(profileOf(work), work.worktree!)}>
                <Icon kind="chat"/>Chat in terminal
              </button>
            )}
            {work.workspace_bytes !== undefined && <button disabled={starting} onClick={() => setDiscarding(true)}>
              Delete workspace</button>}
          </div>
        </div>
        {discarding && <div className="missionBox missionRecovery">
          <p>Delete this mission’s workspace ({diskSize(work.workspace_bytes, work.workspace_capped)})? Everything in the worktree is removed. The log is kept.</p>
          {!!work.ignored_files && <p>{ignoredNotice(work.ignored_files)}</p>}
          {work.unapplied && <p>It has changes that were not applied to the project. They will be lost.</p>}
          <div className="row">
            <button disabled={starting} onClick={() => setDiscarding(false)}>Cancel</button>
            <button className="danger" disabled={starting} onClick={discard}>Delete workspace</button>
          </div>
        </div>}
        {work.unfinished_apply && <div className="missionBox missionRecovery" role="alert">
          <h3>Unfinished apply</h3>
          <p>{work.apply_error}</p>
        </div>}
        <div className="missionFacts">
          <div><small>Model</small><b title={work.native_model || profileOf(work).model}>{modelName(work, work.native_model)}</b></div>
          <div><small>Elapsed</small><b>{elapsed(work)}</b></div>
          <div><small>Created</small><b title={new Date(work.created * 1000).toLocaleString()}>{clock(work.created)}</b></div>
          <div><small>Delegated by</small><b>{work.parent ? "Follow-up · " + work.parent.slice(0, 8) : work.events?.some(e => e.kind === "created_in_dashboard") ? "You" : "Main"}</b></div>
        </div>
        {work.charges && <small>Recorded calls · {work.charges.micros == null ? "Unpriced" : "$"+(work.charges.micros/1e6).toFixed(6)}{work.charges.unpriced>0 && " · "+work.charges.unpriced+" unpriced"}</small>}
        <div className="missionColumns">
          <div>
            <div className="missionBox">
              <div className="missionIntro">
                <h3>Assignment</h3>
                <button onClick={() => setCopying(true)}>Edit a copy</button>
              </div>
              <small>This run keeps its original instructions. A copy starts a separate mission after approval.</small>
              {copying && <MissionEditor draft={{mode:"copy", job:work}} cancel={() => setCopying(false)}
                save={async (action,args) => {
                  await room(worker.project, action, args);
                  review();
                }}/>}
              {work.task.length > 320 ? <details><summary>{work.task.split("\n")[0].slice(0, 160)}…</summary><pre>{work.task}</pre></details> : <pre>{work.task}</pre>}
              <details><summary>Acceptance checks</summary><pre>{work.acceptance}</pre></details>
            </div>
            {!!work.warnings?.length && <div className="missionBox"><WorkspaceWarnings list={work.warnings}/></div>}
            {work.recovery && <div className="missionBox missionRecovery">
              <h3>Recovered files · Unverified</h3>
              <p>Found {work.recovery.count} changed {work.recovery.count === 1 ? "file" : "files"} in the isolated worktree. Inspect the changes below before retrying or using them.</p>
              <code>{work.recovery.worktree}</code>
            </div>}
            {work.recovery_error && <p role="alert">{work.recovery_error}</p>}
            {result && <div className="missionBox"><h3>{work.state === "failed" ? "Run error" : "Result"}</h3><pre>{result}</pre></div>}
            {verdict && <div className="missionBox"><h3>Main review</h3><pre>{verdict}</pre></div>}
            {work.answer && <div className="missionBox"><h3>Decision</h3><pre>{work.answer}</pre></div>}
            {work.base === "folder" && <div className="missionBox">
              <h3>Folder mode · live files</h3>
              <p>This mission uses the project folder directly. Changes may already be present even if the mission failed.</p>
              <code>{work.worktree}</code>
            </div>}
            {work.base !== "folder" && work.worktree && work.state !== "queued" && <MissionFiles key={revision} path={work.worktree}
              reply={active||work.chat_error||work.discarded?undefined:message=>chat(profileOf(work),work.worktree!,message)}
              work={work} project={worker.project} reload={() => reload((n) => n + 1)} fail={setError}/>}
            {work.evidence && <Evidence text={work.evidence}/>}
          </div>
          <div>
            {work.activity && <div className="missionBox">
              <h3>Tool activity · {work.activity.count}</h3>
              <ol className="missionSteps">
                {[...work.activity.steps].reverse().map((step, i) =>
                  <li key={work.activity!.count - i}><span>{step.label}</span><time>{clock(step.created)}</time></li>)}
              </ol>
              {work.activity.count > work.activity.steps.length && <small>Showing the latest {work.activity.steps.length} actions</small>}
            </div>}
            <div className="missionBox">
              <h3>Activity</h3>
              <ol className="missionTimeline">
                {work.events?.map((event, i) => <li key={i}><b>{stateName(event.kind)}</b><time>{clock(event.created)}</time></li>)}
              </ol>
            </div>
            <div className="missionBox">
              <h3>Workspace</h3>
              {work.base === "folder" ? <small>Folder mode · direct edits</small> :
                <><small>Base revision</small><code title={work.base}>{work.base.slice(0, 12)}</code></>}
              {work.discarded && <p>Workspace deleted.</p>}
              {work.source && <><small>Source mission</small><code>{work.source.slice(0, 8)}</code></>}
              {work.worktree && <><small>{work.base === "folder" ? "Project folder" : "Worktree"}</small><code>{work.worktree}</code></>}
              {!!work.excludes_changes && <p>Local changes were excluded at dispatch.</p>}
            </div>
          </div>
        </div>
        {work.log && <details className="missionBox missionLog">
          <summary>Native CLI log</summary><pre>{work.log}</pre>
        </details>}
      </>}
    </section>
  );
}
