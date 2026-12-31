import { MemoryPanel } from "./Memory";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { load, type Profile } from "./Agents";
import {
  ProjectRoom,
  room,
  type RoomView,
  type WorkerTab,
} from "./ProjectRoom";

type Project = {
  id: number;
  path: string;
  profile: Profile;
  routine: boolean;
  memory: boolean;
  auto: boolean;
  report: string;
  schedule?: Schedule;
};
type Job = {
  id: number;
  project: number;
  task: string;
  scheduled: boolean;
  result: string;
  answer: string;
  state: string;
  profile: Profile;
  updated: number;
};
export type Board = {
  projects: Project[];
  jobs: Job[];
  checked: number;
  interval: number;
  room_inbox: { id: string; project: number; state: string; task: string }[];
};
const pending = (j: Job) =>
  ["decision", "review", "proposal"].includes(j.state);
const when = (t: number) => new Date(t * 1000).toLocaleString();
const describe = (p: Profile) =>
  [p.provider, p.model || "default model", p.effort || "default effort"].join(
    " · ",
  );
const pages = [
  "Missions",
  "Workspace",
  "Memory",
  "Automation",
  "Reports",
  "Settings",
] as const;
export type ProjectPage = (typeof pages)[number];
const name = (path: string) => path.split("/").pop() || path;
function request<T>(action: string, args: object = {}) {
  return invoke<T>("manage_projects", { action, args });
}

type Schedule = {
  goal: string;
  main: Profile;
  minutes: number;
  remaining: number;
  next: number;
  work: boolean;
  summary: string;
  updated: number;
};
function GoalEditor({
  project,
  main,
  proposal,
  blocked,
  update,
}: {
  project: Project;
  main: Profile;
  proposal?: Job;
  blocked: boolean;
  update: (action: string, args: object) => Promise<void>;
}) {
  const s = project.schedule;
  const [goal, setGoal] = useState(proposal?.task ?? s?.goal ?? "");
  const [minutes, setMinutes] = useState(s?.minutes ?? 60);
  const [remaining, setRemaining] = useState(3);
  const [work, setWork] = useState(false);
  const [pending, setPending] = useState(false);
  const form = useRef<HTMLDetailsElement>(null);
  const running = !!s?.next;
  async function act(action: string) {
    setPending(true);
    try {
      await update(action, {
        project: project.id,
        main,
        goal,
        work,
        minutes,
        remaining,
        proposal: proposal?.id,
      });
    } finally {
      setPending(false);
    }
  }
  return (
    <div className="schedule">
      {s && (
        <>
          <div className="row">
            <b>
              {blocked
                ? "Waiting"
                : s.remaining === 0
                  ? "No checks left"
                  : !running
                    ? "Paused"
                    : s.next * 1000 <= Date.now()
                      ? "Due"
                      : "Scheduled"}
            </b>
            <small>
              {s.remaining} checks left ·{" "}
              {s.work ? "May delegate" : "Report only"}
            </small>
            {(!!s.remaining || running) && (
              <>
                <button
                  disabled={blocked || pending || !s.remaining}
                  onClick={() => act("check_now")}
                >
                  {running ? "Check now" : "Resume now"}
                </button>
                {running && (
                  <button disabled={pending} onClick={() => act("pause")}>
                    Pause
                  </button>
                )}
              </>
            )}
          </div>
          <p>{s.goal}</p>
          <small>
            {describe(s.main)} · Every {s.minutes} min
            {running && !blocked ? " · Next " + when(s.next) : ""}
          </small>
          {s.summary && (
            <>
              <h3>Main report · {when(s.updated)}</h3>
              <pre>{s.summary}</pre>
            </>
          )}
        </>
      )}
      {(!blocked || proposal) && (
        <details open={!!proposal} ref={form}>
          <summary>
            {proposal
              ? "Review proposed schedule"
              : s
                ? "Replace schedule"
                : "Schedule Main Agent"}
          </summary>
          <label>
            Goal and stopping criteria
            <textarea
              aria-label="Scheduled goal"
              maxLength={4000}
              rows={3}
              value={goal}
              onChange={(e) => setGoal(e.target.value)}
              placeholder="Check test progress. Stop when all tests pass. Ask before changing dependencies."
            />
          </label>
          <div className="row">
            <label>
              Interval{" "}
              <select
                aria-label="Check interval"
                value={minutes}
                onChange={(e) => setMinutes(Number(e.target.value))}
              >
                <option value={15}>15 minutes</option>
                <option value={60}>Hourly</option>
                <option value={240}>4 hours</option>
                <option value={1440}>Daily</option>
              </select>
            </label>
            <label>
              Check limit{" "}
              <input
                type="number"
                aria-label="Check limit"
                min={1}
                max={24}
                value={remaining || ""}
                onChange={(e) => setRemaining(Number(e.target.value))}
              />
            </label>
          </div>
          <label>
            <input
              type="checkbox"
              checked={work}
              onChange={(e) => setWork(e.target.checked)}
            />{" "}
            Let Main propose one project task per check
          </label>
          <p>
            {main.model
              ? describe(main)
              : "Choose a Main model in Agent settings."}{" "}
            · Starts now while Dashboard is open. Up to {remaining} paid Main
            calls{work ? " and " + remaining + " project calls" : ""}.{" "}
            {work &&
              (project.routine
                ? "Project tasks run automatically and can edit files."
                : "Project tasks require Dashboard review.")}
          </p>
          <div className="row">
            <button
              className="primary"
              disabled={
                pending ||
                !main.model ||
                !goal.trim() ||
                remaining < 1 ||
                remaining > 24 ||
                !Number.isInteger(remaining)
              }
              onClick={async () => {
                await act("schedule");
                if (form.current) form.current.open = false;
              }}
            >
              Start schedule
            </button>
            {proposal && (
              <button onClick={() => update("reject", { id: proposal.id })}>
                Reject proposal
              </button>
            )}
          </div>
        </details>
      )}
    </div>
  );
}

export function Management({
  start,
  forgetMain,
  selectWorker,
  settings,
  ready,
  onBoard,
  request: opened,
}: {
  onBoard:(board:Board)=>void;
  request?: { project: number; memory?: boolean };
  forgetMain: (project: number) => void;
  start: (view: RoomView, profile: Profile) => void;
  selectWorker: (worker: WorkerTab) => void;
  settings: () => void;
  ready: boolean;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const [board, setBoard] = useState<Board>({
    projects: [],
    jobs: [],
    checked: 0,
    interval: 0,
    room_inbox: [],
  });
  useEffect(() => {
    if (opened) {
      setSelected(opened.project);
      setPage(opened.memory?"Memory":"Missions");
      if (!modal.current?.open) show();
    }
  }, [opened]);
  const [error, setError] = useState("");
  const [roomViews, setRoomViews] = useState<Record<number, RoomView>>({});
  const [roomOpening, setRoomOpening] = useState<number>();
  const [visible, setVisible] = useState(false);
  const [selected, setSelected] = useState<number>();
  const [remove, setRemove] = useState<number>();
  const [query, setQuery] = useState("");
  const [page, setPage] = useState<ProjectPage>("Missions");
  const [unconfigured, setUnconfigured] = useState<number>();
  const [roomError, setRoomError] = useState("");
  const p = board.projects.find((p) => p.id === selected) ?? board.projects[0];
  const currentId = p?.id;
  const content = useRef<HTMLDivElement>(null);
  useEffect(() => {
    setPage(opened?.project===currentId&&opened?.memory?"Memory":"Missions");
  }, [currentId]);
  useEffect(() => {
    if (content.current) content.current.scrollTop = 0;
    setRemove(undefined);
  }, [page, currentId]);
  useEffect(() => {
    if (!visible || currentId === undefined) return;
    const id = currentId;
    let disposed = false;
    let timer = 0;
    setRoomError("");
    async function refreshRoom() {
      try {
        const view = await room<RoomView>(id, "view");
        if (disposed) return;
        setRoomViews({ [id]: view });
        setUnconfigured(undefined);
        setRoomError("");
      } catch (e) {
        if (disposed) return;
        if (String(e).includes("Main has not been set up")) {
          setUnconfigured(id);
          return;
        }
        setRoomError(String(e));
      }
      timer = window.setTimeout(refreshRoom, 1500);
    }
    void refreshRoom();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [visible, currentId, unconfigured === currentId]);
  const [answers, setAnswers] = useState<Record<number, string>>({});
  const [busy, setBusy] = useState<number[]>([]);
  const previous = useRef<Set<string> | undefined>(undefined);
  const [reportUpdates, setReportUpdates] = useState<number[]>([]);
  useEffect(() => {
    if (
      visible &&
      page === "Reports" &&
      currentId &&
      reportUpdates.includes(currentId)
    )
      setReportUpdates((ids) => ids.filter((id) => id !== currentId));
  }, [visible, page, currentId, reportUpdates]);
  const revision = useRef(0);
  const profiles = load();
  useEffect(() => {
    void invoke("room_worker_default", {
      profile: load().project,
      initialize: true,
    }).catch((e) => setError(String(e)));
  }, []);
  const queue = board.jobs.filter(pending);
  const proposals = queue.filter((j) => j.state === "proposal");
  const running = board.jobs.filter((j) => j.state === "running");
  const history = board.jobs
    .filter((j) => !pending(j) && j.state !== "running")
    .reverse();
  async function update(action = "poll", args: object = {}) {
    const id = ++revision.current;
    try {
      const data = await request<Board>(action, args);
      if (
        action === "remove" &&
        "project" in args &&
        typeof args.project === "number"
      ) {
        const project = args.project;
        forgetMain(project);
        setRemove(undefined);
        setSelected((id) => (id === project ? undefined : id));
        setRoomViews((current) => {
          const next = { ...current };
          delete next[project];
          return next;
        });
      }
      if (id !== revision.current) return;
      const reports = data.jobs.filter(
        (j) =>
          j.scheduled &&
          ["failed", "interrupted", "done", "reported"].includes(j.state),
      );
      const seen = previous.current;
      if (seen) {
        const changed = reports.filter((j) => !seen.has(j.id + j.state));
        setReportUpdates((ids) =>
          [...new Set([...ids, ...changed.map((j) => j.project)])].filter(
            (id) => data.projects.some((project) => project.id === id),
          ),
        );
      }
      previous.current = new Set(reports.map((j) => j.id + j.state));
      setBoard(data);
      onBoard(data);
      if (action === "add" && "path" in args) {
        setQuery("");
        setSelected(
          data.projects.find((p) => p.path === args.path)?.id ??
            data.projects.at(-1)?.id,
        );
      }
      if (action !== "poll") setError("");
    } catch (e) {
      setError(String(e));
    }
  }
  useEffect(() => {
    void update();
    const timer = setInterval(() => void update(), 4000);
    return () => clearInterval(timer);
  }, []);
  async function add() {
    try {
      const path = await invoke<string | null>("choose_project");
      if (path)
        await update("add", {
          path,
          profile: profiles.project,
          auto: profiles.auto,
          memory: profiles.memory,
        });
    } catch (e) {
      setError(String(e));
    }
  }
  async function approve(id: number) {
    setBusy((ids) => [...ids, id]);
    setError("");
    try {
      await request("approve", { id });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy((ids) => ids.filter((x) => x !== id));
      void update();
    }
  }
  async function updateRoom(id: number, action: string, args: object) {
    const data = await room<RoomView>(id, action, args);
    setRoomViews((current) => ({ ...current, [id]: data }));
    return data;
  }
  async function launch(project: Project) {
    setRoomOpening(project.id);
    setError("");
    try {
      let view: RoomView;
      try {
        view = await updateRoom(project.id, "view", {});
      } catch (e) {
        if (!String(e).includes("Main has not been set up")) throw e;
        if (!profiles.main.model) {
          modal.current?.close();
          settings();
          return;
        }
        view = await updateRoom(project.id, "setup", { main: profiles.main });
      }
      const profile = JSON.parse(view.settings.main_profile) as Profile;
      modal.current?.close();
      start(view, profile);
    } catch (e) {
      setError(String(e));
    } finally {
      setRoomOpening(undefined);
    }
  }
  async function initialize(project: Project) {
    if (!profiles.main.model) {
      modal.current?.close();
      settings();
      return;
    }
    setRoomOpening(project.id);
    try {
      await updateRoom(project.id, "setup", { main: profiles.main });
      setUnconfigured(undefined);
      setError("");
    } catch (e) {
      setError(String(e));
    } finally {
      setRoomOpening(undefined);
    }
  }
  function show() {
    setVisible(true);
    modal.current?.showModal();
    void update("refresh");
  }
  const waiting = (id: number) =>
    [...queue, ...board.room_inbox].filter((j) => j.project === id).length;
  const matches = board.projects.filter((p) =>
    p.path.toLowerCase().includes(query.trim().toLowerCase()),
  );
  function job(j: Job) {
    const project = board.projects.find((p) => p.id === j.project);
    return (
      <div key={j.id} className="assignment">
        <div className="row">
          <b title={project?.path}>
            {project && name(project.path)} · #{j.project}
          </b>
          <span className={pending(j) ? "pending" : ""}>{j.state}</span>
          <small>{when(j.updated)}</small>
        </div>
        <small>
          {j.scheduled && "Scheduled · "}
          {project?.path} · Task #{j.id} · {describe(j.profile)}
        </small>
        <pre>{j.task}</pre>
        {j.result && <pre>{j.result}</pre>}
        {j.answer && <pre>Your decision · {j.answer}</pre>}
        {pending(j) && (
          <div className="row">
            {j.state === "decision" ? (
              <>
                <input
                  placeholder="Your decision for Main"
                  aria-label={"Decision " + j.id}
                  value={answers[j.id] || ""}
                  onChange={(e) =>
                    setAnswers({ ...answers, [j.id]: e.target.value })
                  }
                />
                <button
                  className="primary"
                  disabled={!answers[j.id]?.trim()}
                  onClick={() =>
                    update("resolve", { id: j.id, answer: answers[j.id] })
                  }
                >
                  Record answer
                </button>
              </>
            ) : (
              <button
                className="primary"
                disabled={busy.includes(j.id)}
                onClick={() => approve(j.id)}
              >
                Approve & run
              </button>
            )}
            <button
              disabled={busy.includes(j.id)}
              onClick={() => update("reject", { id: j.id })}
            >
              Reject
            </button>
          </div>
        )}
      </div>
    );
  }
  return (
    <>
      <button className="action" title="Projects and decisions" onClick={show}>
        <span>☷</span>Projects & decisions
        <kbd
          className={
            queue.length + board.room_inbox.length || reportUpdates.length
              ? "pending"
              : ""
          }
        >
          {error
            ? "!"
            : queue.length + board.room_inbox.length
              ? queue.length + board.room_inbox.length + " waiting"
              : reportUpdates.length
                ? reportUpdates.length + " updated"
                : running.length
                  ? running.length + " active"
                  : board.projects.length}
        </kbd>
      </button>
      <dialog
        ref={modal}
        className="management"
        onClose={() => {
          setVisible(false);
          setRemove(undefined);
          setQuery("");
        }}
        aria-label="Projects and decisions"
      >
        <div className="projectBar">
          <h2>Projects</h2>
          <small>
            {board.projects.length}{" "}
            {board.projects.length === 1 ? "folder" : "folders"}
          </small>
          <button
            aria-label="Close projects"
            onClick={() => modal.current?.close()}
          >
            ×
          </button>
        </div>
        {error && <div role="alert">{error}</div>}
        <div className="projectBrowser">
          <div className="projectRail">
            <input
              type="search"
              aria-label="Search projects"
              placeholder="Search projects"
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <div className="projectList">
              {matches.map((p) => (
                <button
                  key={p.id}
                  title={p.path}
                  aria-pressed={p.id === currentId}
                  onClick={() => {
                    setSelected(p.id);
                    setPage("Missions");
                  }}
                >
                  <svg
                    width="18"
                    height="18"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.6"
                    aria-hidden="true"
                  >
                    <path d="M2 7V5a1 1 0 0 1 1-1h6l3 3h9a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V7h20" />
                  </svg>
                  <span>
                    <b>{name(p.path)}</b>
                    <small>
                      {p.path.slice(0, -name(p.path).length) || p.path}
                    </small>
                  </span>
                  {reportUpdates.includes(p.id) && (
                    <em title="New scheduled activity">New</em>
                  )}
                  {!!waiting(p.id) && (
                    <em title="Needs attention">{waiting(p.id)}</em>
                  )}
                </button>
              ))}
              {!matches.length && query && <p>No matching projects</p>}
            </div>
            <button onClick={add}>＋ Add project</button>
          </div>
          {!p ? (
            <div className="projectBlank">
              <h2>Add your first project</h2>
              <p>Choose a trusted folder. Git is optional.</p>
              <button className="primary" onClick={add}>
                Add project
              </button>
            </div>
          ) : (
            <div className="managed" key={p.id}>
              <div className="projectHeading">
                <div>
                  <h2>{name(p.path)}</h2>
                  <small title={p.path}>{p.path}</small>
                </div>
                <button
                  className="primary"
                  disabled={!ready || roomOpening === p.id}
                  onClick={() => launch(p)}
                >
                  Open Main
                </button>
              </div>
              <div
                className="projectPages"
                role="group"
                aria-label="Project sections"
              >
                {pages.map((label) => (
                  <button
                    key={label}
                    aria-pressed={page === label}
                    onClick={() => setPage(label)}
                  >
                    {label}
                    {label === "Reports" && reportUpdates.includes(p.id) && (
                      <span className="pending"> •</span>
                    )}
                  </button>
                ))}
              </div>
              <div className="projectScroll" ref={content}>
                {page === "Missions" && (
                  <>
                    {proposals.some((j) => j.project === p.id) && (
                      <button
                        className="pending"
                        onClick={() => setPage("Automation")}
                      >
                        Review proposed schedule →
                      </button>
                    )}
                    {[...queue, ...running]
                      .filter(
                        (j) => j.project === p.id && j.state !== "proposal",
                      )
                      .map(job)}
                  </>
                )}
                {roomError && <p role="alert">{roomError}</p>}
                {!roomViews[p.id] &&
                  page !== "Memory" &&
                  page !== "Settings" &&
                  page !== "Reports" &&
                  !roomError &&
                  (unconfigured === p.id ? (
                    <div className="projectBlank">
                      <h2>Set up project Main</h2>
                      <p>
                        {profiles.main.model
                          ? describe(profiles.main)
                          : "Choose a Main model in Agent settings."}
                      </p>
                      <button
                        disabled={roomOpening === p.id}
                        onClick={() => initialize(p)}
                      >
                        {profiles.main.model
                          ? "Set up without starting"
                          : "Agent settings"}
                      </button>
                    </div>
                  ) : (
                    <p>Loading project…</p>
                  ))}
                {roomViews[p.id] && (
                  <ProjectRoom
                    key={p.id}
                    view={roomViews[p.id]}
                    page={page}
                    visible={visible}
                    change={async (id, action, args) => {
                      await updateRoom(id, action, args);
                      if (action === "workspace") {
                        window.dispatchEvent(new Event("dashboard-workspace"));
                        await update("refresh");
                      }
                    }}
                    selectWorker={(worker) => {
                      modal.current?.close();
                      selectWorker(worker);
                    }}
                  />
                )}
                {visible&&page==="Memory"&&<MemoryPanel key={`memory-${p.id}`} project={p.id} path={p.path} selectWorker={worker=>{modal.current?.close();selectWorker(worker)}}/>}
                <div hidden={page !== "Automation"}>
                  <h3>Scheduled checks</h3>
                  <GoalEditor
                    key={
                      p.id +
                      "-" +
                      (proposals.find((j) => j.project === p.id)?.id ?? "")
                    }
                    project={p}
                    main={profiles.main}
                    proposal={proposals.find((j) => j.project === p.id)}
                    blocked={[...queue, ...running, ...board.room_inbox.filter(j=>j.state!=="memory")].some(
                      (j) => j.project === p.id,
                    )}
                    update={update}
                  />
                  <small>
                    #{p.id} · {describe(p.profile)}
                    {p.auto ? " · Legacy schedule may fill defaults" : ""}
                    {p.memory ? " · Memory export" : ""}
                  </small>
                  <label>
                    <input
                      type="checkbox"
                      checked={p.routine}
                      onChange={(e) =>
                        update("routine", {
                          project: p.id,
                          enabled: e.target.checked,
                        })
                      }
                    />{" "}
                    Allow legacy scheduled tasks without Dashboard review
                  </label>
                  {p.routine && (
                    <small>
                      Delegations can edit files and use paid calls. Native CLI
                      restrictions still apply.
                    </small>
                  )}
                  {(p.auto !== profiles.auto ||
                    p.memory !== profiles.memory ||
                    describe(p.profile) !== describe(profiles.project)) && (
                    <button
                      title="Replace this project’s legacy settings and pause its schedule"
                      onClick={() =>
                        update("apply", {
                          project: p.id,
                          profile: profiles.project,
                          auto: profiles.auto,
                          memory: profiles.memory,
                        })
                      }
                    >
                      Apply legacy defaults & pause schedule
                    </button>
                  )}
                </div>
                {page === "Settings" && (
                  <>
                    <h3>Agent defaults</h3>
                    <p>
                      New projects use {describe(profiles.project)}. Task text,
                      results and summaries may reach both providers.
                    </p>
                    <button
                      onClick={() => {
                        modal.current?.close();
                        settings();
                      }}
                    >
                      Agent settings
                    </button>
                    <h3>Remove project</h3>
                    <p>
                      Close project sessions and forget tasks and reports. Project
                      files and memories stay on disk. Mission workspaces are
                      deleted, including changes not applied to the project.
                    </p>
                    {remove !== p.id && (
                      <button onClick={() => setRemove(p.id)}>Remove</button>
                    )}
                    {remove === p.id && (
                      <div className="row">
                        <span>
                          End this project’s Main and forget its tasks and
                          reports? Mission workspaces are deleted. Adding the same folder again starts a new
                          discussion and keeps project memories.
                        </span>
                        <button onClick={() => setRemove(undefined)}>
                          Cancel
                        </button>
                        <button
                          className="danger"
                          onClick={() => update("remove", { project: p.id })}
                        >
                          Forget
                        </button>
                      </div>
                    )}
                  </>
                )}
                {page === "Reports" && (
                  <>
                    <h3>Latest local report</h3>
                    <pre>{p.report || "No report yet."}</pre>
                    <div className="row">
                      <label>
                        All projects{" "}
                        <select
                          value={board.interval}
                          onChange={(e) =>
                            update("interval", {
                              minutes: Number(e.target.value),
                            })
                          }
                        >
                          <option value={0}>On demand</option>
                          <option value={15}>Every 15 minutes</option>
                          <option value={60}>Hourly</option>
                          <option value={240}>Every 4 hours</option>
                        </select>
                      </label>
                      <button onClick={() => update("refresh")}>Refresh</button>
                      <small>
                        {board.checked ? when(board.checked) : "No report yet"}
                      </small>
                    </div>
                    <p>
                      Local reports read Git and optional STATUS.md while
                      Dashboard is open. Only the separate Main Agent schedules
                      use model calls.
                    </p>
                    {history.some((j) => j.project === p.id) && (
                      <>
                        <h3>Activity</h3>
                        {history.filter((j) => j.project === p.id).map(job)}
                      </>
                    )}
                  </>
                )}
              </div>
            </div>
          )}
        </div>
      </dialog>
    </>
  );
}
