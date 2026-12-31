import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type ReactNode } from "react";

export type OverviewSession = {
  key: string;
  name: string;
  path: string;
  codex: boolean;
  role?: string;
  state: string;
  since: number;
  unseen?: number;
};
type Snapshot = {
  projects: Record<
    string,
    {
      git: {
        branch: string;
        tracking: string;
        changed: number;
        commit: string;
      } | null;
      note: string;
    }
  >;
  sessions: Record<string, { prompt: string; reply: string; updated: number }>;
};
type Board = {
  projects: { id: number; path: string }[];
  jobs: { id: number; project: number; state: string; task: string }[];
};
const basename = (path: string) => path.split("/").filter(Boolean).pop() || "/";
export function age(ms: number) {
  const m = Math.max(0, Math.floor(ms / 60000));
  if (m < 1) return "now";
  if (m < 60) return m + "m";
  return m < 1440 ? Math.floor(m / 60) + "h" : Math.floor(m / 1440) + "d";
}
const needs = (s: OverviewSession) =>
  ["Permission", "Waiting", "Failed", "Error"].includes(s.state);
const names: Record<string, string> = {
  Permission: "Needs approval",
  Waiting: "Needs input",
  Completed: "Finished",
  Idle: "Ready",
  Connected: "Running",
  Detached: "Running in background",
};
const decisions: Record<string, string> = {
  review: "Task to approve",
  decision: "Decision needed",
  proposal: "Goal to review",
  running: "Delegated task running",
};

export function Overview({
  visible,
  close,
  sessions,
  folders,
  openSession,
  newSession,
  review,
  children,
}: {
  visible: boolean;
  close: () => void;
  sessions: OverviewSession[];
  folders: string[];
  openSession: (key: string) => void;
  newSession: (path: string) => void;
  review: (project: number) => void;
  children?: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [data, setData] = useState<Snapshot>();
  const [board, setBoard] = useState<Board>({ projects: [], jobs: [] });
  const [error, setError] = useState("");
  const paths = [
    ...new Set([
      ...sessions.map((s) => s.path),
      ...board.projects.map((p) => p.path),
      ...folders,
    ]),
  ];
  const pathKey = JSON.stringify(paths);
  const sessionKey = JSON.stringify(
    sessions.filter((s) => !s.codex).map((s) => s.key),
  );
  useEffect(() => {
    if (visible && !dialog.current?.open) dialog.current?.showModal();
    if (!visible) dialog.current?.close();
  }, [visible]);
  useEffect(() => {
    if (!visible) return;
    let disposed = false,
      timer = 0;
    async function read() {
      try {
        const [next, jobs] = await Promise.all([
          invoke<Snapshot>("overview", {
            paths: JSON.parse(pathKey),
            sessions: JSON.parse(sessionKey),
          }),
          invoke<Board>("manage_projects", { action: "poll", args: {} }),
        ]);
        if (disposed) return;
        setData(next);
        setBoard(jobs);
        setError("");
      } catch (e) {
        if (!disposed) setError(String(e));
      } finally {
        if (!disposed) timer = window.setTimeout(read, 5000);
      }
    }
    void read();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [visible, pathKey, sessionKey]);

  const cards = paths
    .map((path) => {
      const id = board.projects.find((p) => p.path === path)?.id;
      const own = sessions.filter((s) => s.path === path);
      const jobs = board.jobs.filter(
        (j) => j.project === id && j.state in decisions,
      );
      const rank =
        own.some(needs) || jobs.some((j) => j.state !== "running")
          ? 0
          : own.some((s) => s.unseen)
            ? 1
            : own.some((s) => s.state === "Working") || jobs.length
              ? 2
              : own.length
                ? 3
                : 4;
      return { path, own, jobs, rank };
    })
    .sort((a, b) => a.rank - b.rank);
  const waiting =
    sessions.filter(needs).length +
    board.jobs.filter((j) => j.state in decisions && j.state !== "running")
      .length;
  const finished = sessions.filter((s) => s.unseen && !needs(s)).length;
  const working = sessions.filter((s) => s.state === "Working").length;
  return (
    <dialog
      ref={dialog}
      className="overview"
      aria-labelledby="overviewTitle"
      onClose={close}
    >
      <div className="row">
        <h2 id="overviewTitle">Overview</h2>
        <button onClick={close}>Close</button>
      </div>
      <p className="tally" role="status">
        <b className={waiting ? "Waiting" : ""}>{waiting} need you</b>
        <b className={finished ? "Completed" : ""}>
          {finished} finished, not viewed
        </b>
        <b className={working ? "Working" : ""}>{working} working</b>
      </p>
      {error && <p role="alert">{error}</p>}
      {children}
      {!cards.length && <p>Open a project to see it here.</p>}
      <div className="cards">
        {cards.map(({ path, own, jobs, rank }) => {
          const info = data?.projects[path];
          const git = info?.git;
          return (
            <section className={"card rank" + rank} key={path}>
              <div className="cardHead">
                <h3 title={path}>{basename(path)}</h3>
                {git && (
                  <small title={"Last commit: " + git.commit}>
                    {git.branch}
                    {git.tracking && " · " + git.tracking}
                    {git.changed
                      ? " · " + git.changed.toLocaleString() + " changed"
                      : " · clean"}
                  </small>
                )}
                <button
                  title={"New session in " + basename(path)}
                  aria-label={"New session in " + basename(path)}
                  onClick={() => newSession(path)}
                >
                  ＋
                </button>
              </div>
              {jobs.map((j) => (
                <button className="cardRow" key={j.id} onClick={() => review(j.project)}>
                  <small className={j.state === "running" ? "Working" : "Waiting"}>
                    {decisions[j.state]}
                  </small>
                  <span>{j.task.slice(0, 160)}</span>
                </button>
              ))}
              {own.map((s) => {
                const chat = data?.sessions[s.key];
                return (
                  <button
                    className="cardRow"
                    key={s.key}
                    onClick={() => openSession(s.key)}
                  >
                    <small className={s.unseen ? "Completed" : s.state}>
                      {s.unseen && !needs(s)
                        ? "Finished · " + age(Date.now() - s.unseen)
                        : (names[s.state] ?? s.state) +
                          (needs(s) || s.state === "Working"
                            ? " · " + age(Date.now() - s.since)
                            : "")}
                    </small>
                    <b>
                      {s.role ? s.role + " · " : ""}
                      {s.name}
                    </b>
                    {chat?.prompt && (
                      <span>
                        <i>You</i> {chat.prompt}
                      </span>
                    )}
                    {chat?.reply && (
                      <span>
                        <i>Agent</i> {chat.reply}
                      </span>
                    )}
                  </button>
                );
              })}
              {info?.note && (
                <p className="cardNote">
                  <i>Latest note</i> {info.note}
                </p>
              )}
              {!own.length && !jobs.length && (
                <p>
                  No running sessions
                  {git?.commit ? " · Last commit: " + git.commit : "."}
                </p>
              )}
            </section>
          );
        })}
      </div>
    </dialog>
  );
}
