import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Board } from "./Management";
import type { WorkerTab } from "./ProjectRoom";
import type { OverviewSession } from "./Overview";

export function FolderActions({ path }: { path: string }) {
  const [error, fail] = useState("");
  function open(editor: boolean) {
    fail("");
    invoke("open_folder", { path, editor }).catch((e) => fail(String(e)));
  }
  return (
    <>
      <button title={path} onClick={() => open(false)}>
        Open folder
      </button>
      <button title={path} onClick={() => open(true)}>
        VS Code
      </button>
      {error && <small role="alert">{error}</small>}
    </>
  );
}

type Item = {
  id: string;
  title: string;
  path: string;
  state: string;
  go: () => void;
  stamp?: number;
  keywords?: string;
};
const alerts = new Set([
  "Permission",
  "Waiting",
  "Completed",
  "Failed",
  "Error",
  "memory",
  "approval",
  "decision",
  "review",
  "proposal",
  "completed",
  "done",
  "reported",
  "blocked",
  "failed",
  "review_failed",
  "interrupted",
]);
const priority = new Set([
  "Permission",
  "Waiting",
  "memory",
  "approval",
  "decision",
  "review",
  "proposal",
]);
export function Desk({
  board,
  workers,
  sessions,
  folders,
  project,
  session,
  mission,
  folder,
  ready,
}: {
  board?: Board;
  workers: WorkerTab[];
  sessions: OverviewSession[];
  folders: string[];
  project: (id: number,memory?:boolean) => void;
  session: (id: string) => void;
  mission: (item: WorkerTab) => void;
  folder: (path: string) => void;
  ready: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const [inbox, setInbox] = useState(false);
  const [query, search] = useState("");
  const [index, select] = useState(0);
  const [enabled, enable] = useState(
    () => localStorage.getItem("alerts") !== "off",
  );
  const [read, mark] = useState<Record<string, string>>(() => {
    try {
      return JSON.parse(localStorage.getItem("readAlerts") || "{}") ?? {};
    } catch {
      return {};
    }
  });
  const previous = useRef<Map<string, string> | undefined>(undefined);
  const recent = useRef(new Map<string, Item>());
  const paths = new Map(board?.projects.map((p) => [p.path, p.id]));
  const items: Item[] = [
    ...sessions.map((s) => ({
      id: "s" + s.key,
      title: s.name,
      keywords: [s.codex?"Codex":"Claude",s.role,"Session"].join(" "),
      path: s.path,
      state: s.state,
      stamp: s.since,
      go: () => session(s.key),
    })),
    ...workers.map((w) => ({
      id: "m" + w.id,
      title: w.role + " · " + w.task,
      keywords: "Mission " + w.profile,
      path: w.path,
      state: w.state,
      stamp: w.updated * 1000,
      go: () => mission(w),
    })),
    ...[...(board?.room_inbox ?? []), ...(board?.jobs ?? [])]
      .filter((j) => !workers.some((w) => w.id === j.id))
      .map((j) => ({
        id: "j" + j.id,
        title: j.task,
        path: board?.projects.find((p) => p.id === j.project)?.path ?? "",
        state: j.state,
        go: () => project(j.project,j.state==="memory"),
      })),
    ...Array.from(new Set([...paths.keys(), ...folders])).map((path) => ({
      id: "p" + path,
      title: path.split("/").at(-1) || path,
      path,
      state: "Project",
      go: () => (paths.has(path) ? project(paths.get(path)!) : folder(path)),
    })),
  ];
  const signature = (i: Item) => i.state + "-" + (i.stamp ?? 0);
  const pending = items.filter((i) => alerts.has(i.state));
  for (const item of items) {
    if (item.state === "Idle" && recent.current.has(item.id))
      pending.push({ ...recent.current.get(item.id)!, go: item.go });
  }
  pending.sort(
    (a, b) =>
      Number(priority.has(b.state)) - Number(priority.has(a.state)) ||
      (b.stamp ?? 0) - (a.stamp ?? 0),
  );
  const unread = pending.filter((i) => read[i.id] !== signature(i));
  function seen(entries: Item[]) {
    const next = Object.fromEntries(
      pending.map((i) => [
        i.id,
        entries.includes(i) ? signature(i) : read[i.id],
      ]),
    );
    mark(next);
    localStorage.setItem("readAlerts", JSON.stringify(next));
  }
  function jump(i: Item) {
    if (pending.includes(i)) seen([i]);
    ref.current?.close();
    i.go();
  }
  const latest = useRef(() => {});
  const onOpen = useRef<(key: string) => void>(() => {});
  onOpen.current = (key) => {
    const item =
      pending.find((i) => i.id === key) ?? items.find((i) => i.id === key);
    if (item && !document.querySelector("dialog[open]")) jump(item);
  };
  useEffect(() => {
    if (!ready || !board) return;
    const last = previous.current;
    previous.current = new Map(items.map((i) => [i.id, i.state]));
    for (const i of items) {
      if (i.state === "Completed") recent.current.set(i.id, i);
      else if (i.state !== "Idle") recent.current.delete(i.id);
      if (
        !last ||
        !enabled ||
        !alerts.has(i.state) ||
        last.get(i.id) === i.state ||
        document.hasFocus()
      )
        continue;
      const kind =
        i.id[0] === "s" ? "Session" : i.id[0] === "m" ? "Mission" : "Project";
      invoke("alert", {
        key: i.id,
        status: kind + " · " + i.state.replaceAll("_", " "),
      }).catch(console.warn);
    }
  });
  function show(mode: boolean) {
    setInbox(mode);
    search("");
    select(0);
    ref.current?.showModal();
    requestAnimationFrame(() => ref.current?.querySelector("input")?.focus());
  }
  latest.current = () => show(false);
  useEffect(() => {
    const unlisten = listen<string>("dashboard-open", (e) =>
      onOpen.current(e.payload),
    );
    function key(e: KeyboardEvent) {
      if (
        e.ctrlKey &&
        e.shiftKey &&
        e.code === "KeyP" &&
        !document.querySelector("dialog[open]")
      ) {
        e.preventDefault();
        latest.current();
      }
    }
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("keydown", key, true);
      void unlisten.then((stop) => stop());
    };
  }, []);
  const matches = (inbox ? pending : items).filter((i) =>
    [i.title, i.path, i.state, i.id, i.keywords]
      .join(" ")
      .toLowerCase()
      .includes(query.trim().toLowerCase()),
  );
  const cursor = Math.min(index, matches.length - 1);
  return (
    <>
      <div className="deskActions">
        <button title="Quick search · Ctrl+Shift+P" onClick={() => show(false)}>
          ⌕ Search
        </button>
        <button onClick={() => show(true)}>Inbox {unread.length || ""}</button>
      </div>
      <dialog
        ref={ref}
        className="jumpBox"
        aria-label={inbox ? "Inbox" : "Quick search"}
      >
        <div className="row">
          <b>{inbox ? "Inbox" : "Quick search"}</b>
          <button onClick={() => ref.current?.close()}>Close</button>
        </div>
        <input
          type="search"
          placeholder={
            inbox ? "Filter notifications" : "Projects, sessions and missions"
          }
          value={query}
          onChange={(e) => {
            search(e.target.value);
            select(0);
          }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return;
            if (e.key === "Enter" && matches[cursor]) jump(matches[cursor]);
            if (["ArrowDown", "ArrowUp"].includes(e.key)) {
              e.preventDefault();
              select(
                Math.max(
                  0,
                  Math.min(
                    matches.length - 1,
                    cursor + (e.key === "ArrowDown" ? 1 : -1),
                  ),
                ),
              );
              requestAnimationFrame(() =>
                ref.current
                  ?.querySelector(".jumpResults [aria-current=true]")
                  ?.scrollIntoView({ block: "nearest" }),
              );
            }
          }}
        />
        {inbox && (
          <div className="row">
            <label>
              <input
                type="checkbox"
                checked={enabled}
                onChange={(e) => {
                  enable(e.target.checked);
                  localStorage.setItem(
                    "alerts",
                    e.target.checked ? "on" : "off",
                  );
                }}
              />{" "}
              Desktop alerts
            </label>
            <button onClick={() => seen(pending)}>Mark all read</button>
          </div>
        )}
        <div className="jumpResults">
          {matches.map((i, n) => (
            <button
              key={i.id}
              aria-current={cursor === n}
              onClick={() => jump(i)}
            >
              <small>
                {unread.includes(i) ? "● " : ""}
                {i.state.replaceAll("_", " ")}
              </small>
              <span>{i.title}</span>
              <small>{i.path}</small>
            </button>
          ))}
          {!matches.length && (
            <p>{inbox ? "No matching notifications" : "No matches"}</p>
          )}
        </div>
      </dialog>
    </>
  );
}
