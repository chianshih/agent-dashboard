import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { load, type Profile } from "./Agents";
import { ProjectRoom, room, type RoomView, type WorkerTab } from "./ProjectRoom";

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
type Board = {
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
  alerts,
  ready,
  request: opened,
}: {
  request: number;
  forgetMain: (project: number) => void;
  start: (view: RoomView, profile: Profile) => void;
  selectWorker: (worker: WorkerTab) => void;
  settings: () => void;
  alerts: boolean;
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
    if (opened && !modal.current?.open) modal.current?.showModal();
  }, [opened]);
  const [error, setError] = useState("");
  const [roomViews, setRoomViews] = useState<Record<number, RoomView>>({});
  const [roomOpening, setRoomOpening] = useState<number>();
  const roomIds = Object.keys(roomViews).join(",");
  useEffect(() => {
    if (!roomIds) return;
    let disposed = false;
    let timer = 0;
    async function refreshRooms() {
      const ids = roomIds.split(",").map(Number);
      const results = await Promise.allSettled(ids.map((id) => room<RoomView>(id,"view")));
      if (disposed) return;
      setRoomViews((current) => {
        const next = { ...current };
        results.forEach((result, index) => {
          if (result.status === "fulfilled" && next[ids[index]])
            next[ids[index]] = result.value;
        });
        return next;
      });
      timer = window.setTimeout(refreshRooms,1000);
    }
    void refreshRooms();
    return () => { disposed = true; clearTimeout(timer); };
  }, [roomIds]);
  const [answers, setAnswers] = useState<Record<number, string>>({});
  const [remove, setRemove] = useState<number>();
  const [busy, setBusy] = useState<number[]>([]);
  const previous = useRef<Set<string> | undefined>(undefined);
  const revision = useRef(0);
  const profiles = load();
  useEffect(() => {
    void invoke("room_worker_default", { profile: load().project, initialize: true })
      .catch((e) => setError(String(e)));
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
      if (action === "remove" && "project" in args && typeof args.project === "number") {
        const project = args.project;
        forgetMain(project);
        setRemove(undefined);
        setRoomViews((current) => {
          const next = { ...current };
          delete next[project];
          return next;
        });
      }
      if (id !== revision.current) return;
      const seen = previous.current;
      if (alerts && seen) {
        const changes = data.jobs.filter((j) => !seen.has(j.id + j.state));
        const status = changes.some(pending) || data.room_inbox.some((item) => !seen.has(item.id + item.state))
          ? "Decision"
          : changes.some(
                (j) =>
                  j.scheduled && ["failed", "interrupted"].includes(j.state),
              )
            ? "ScheduleError"
            : changes.some(
                  (j) => j.scheduled && ["done", "reported"].includes(j.state),
                )
              ? "Report"
              : null;
        if (status)
          void invoke("notify_waiting", { status }).catch(console.warn);
      }
      previous.current = new Set([...data.jobs.map((j) => j.id + j.state), ...data.room_inbox.map((item) => item.id + item.state)]);
      setBoard(data);
      if (action !== "poll") setError("");
    } catch (e) {
      setError(String(e));
    }
  }
  useEffect(() => {
    void update();
    const timer = setInterval(() => void update(), 4000);
    return () => clearInterval(timer);
  }, [alerts]);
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
      } catch {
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
  async function showRoom(project: Project) {
    setError("");
    try {
      if (roomViews[project.id]) {
        setRoomViews((current) => {
          const next = { ...current };
          delete next[project.id];
          return next;
        });
      } else {
        await updateRoom(project.id, "view", {});
      }
    } catch (e) {
      setError(String(e));
    }
  }
  function show() {
    modal.current?.showModal();
    void update("refresh");
  }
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
        <kbd className={queue.length + board.room_inbox.length ? "pending" : ""}>
          {error
            ? "!"
            : queue.length + board.room_inbox.length
              ? queue.length + board.room_inbox.length + " waiting"
              : running.length
                ? running.length + " active"
                : board.projects.length}
        </kbd>
      </button>
      <dialog
        ref={modal}
        className="management"
        aria-label="Projects and decisions"
      >
        <div className="row">
          <h2>Projects & decisions</h2>
          <button onClick={() => modal.current?.close()}>Close</button>
        </div>
        <p>In chat mode, asking Main to create a report, investigate, implement, review or test can start paid mission agents immediately. Simple questions and planning stay in chat.</p>
        <button onClick={() => { modal.current?.close(); settings(); }}>Agent settings</button>
        {error && <p role="alert">{error}</p>}
        {board.room_inbox.filter((item) => !roomViews[item.project]).map((item) => {
          const p = board.projects.find((project) => project.id === item.project);
          return p && (
            <div className="row roomItem" key={item.id}>
              <button onClick={() => showRoom(p)}>{name(p.path)} · {item.state}</button>
              <span title={item.task}>{item.task}</span>
            </div>
          );
        })}
        {!!(queue.length + running.length) && (
          <>
            <h3>Needs attention & active work</h3>
            {proposals.length > 0 && (
              <p className="pending">
                Review proposed goals under Managed folders.
              </p>
            )}
            {queue.filter((j) => j.state !== "proposal").map(job)}
            {running.map(job)}
            <p>
              Open legacy requests hold the next scheduled check for that project.
            </p>
          </>
        )}
        <div className="row">
          <h3>Managed folders · {board.projects.length}</h3>
          <button onClick={add}>Add project</button>
        </div>
        <p>
          New projects use {describe(profiles.project)}
          {profiles.memory ? " with legacy notes enabled" : ""}. Task text,
          results and project summaries may reach both providers.
        </p>
        {board.projects.map((p) => (
          <div className="managed" key={p.id}>
            <div className="row">
              <strong>{p.path}</strong>
              <button className="primary" disabled={!ready || roomOpening === p.id}
                onClick={() => launch(p)}>Open project Main</button>
              <button onClick={() => showRoom(p)}>{roomViews[p.id] ? "Hide project room" : "Project room"}</button>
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
              <button onClick={() => setRemove(p.id)}>Remove</button>
            </div>
            {remove === p.id && (
              <div className="row">
                <span>End this project’s Main and forget its tasks and reports? Adding the same folder again starts a new discussion and keeps project memories.</span>
                <button onClick={() => setRemove(undefined)}>Cancel</button>
                <button
                  className="danger"
                  onClick={() => update("remove", { project: p.id })}
                >
                  Forget
                </button>
              </div>
            )}
            <small>
              #{p.id} · {describe(p.profile)}
              {p.auto ? " · Legacy schedule may fill defaults" : ""}
              {p.memory ? " · Legacy notes" : ""}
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
            {roomViews[p.id] && (
              <ProjectRoom
                key={p.id}
                view={roomViews[p.id]}
                change={async (id, action, args) => { await updateRoom(id, action, args); }}
                selectWorker={(worker) => { modal.current?.close(); selectWorker(worker); }}
              />
            )}
            <GoalEditor
              key={
                p.id +
                "-" +
                (proposals.find((j) => j.project === p.id)?.id ?? "")
              }
              project={p}
              main={profiles.main}
              proposal={proposals.find((j) => j.project === p.id)}
              blocked={[...queue, ...running, ...board.room_inbox].some((j) => j.project === p.id)}
              update={update}
            />
            <details open>
              <summary>Latest local report</summary>
              <pre>{p.report}</pre>
            </details>
          </div>
        ))}
        <div className="row">
          <label>
            Local reports{" "}
            <select
              value={board.interval}
              onChange={(e) =>
                update("interval", { minutes: Number(e.target.value) })
              }
            >
              <option value={0}>On demand</option>
              <option value={15}>Every 15 minutes</option>
              <option value={60}>Hourly</option>
              <option value={240}>Every 4 hours</option>
            </select>
          </label>
          <button onClick={() => update("refresh")}>Refresh</button>
          <small>{board.checked ? when(board.checked) : "No report yet"}</small>
        </div>
        <p>
          Local reports read Git and optional STATUS.md while Dashboard is open.
          Only the separate Main Agent schedules use model calls.
        </p>
        {history.length > 0 && (
          <details>
            <summary>Activity · {history.length}</summary>
            {history.map(job)}
          </details>
        )}
      </dialog>
    </>
  );
}
