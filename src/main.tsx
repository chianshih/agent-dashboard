import {bounds,divide,geometry,keep,leaves,owner,resize,restore,type Tree,type Axis,type Layouts,type Box} from "./layout";
import {PaneDividers} from "./PaneDividers";
import {DockedDiff} from "./DockedDiff";
import { sessionState, type Status, type Signal } from "./sessionState";
import { Files } from "./Files";
import { Desk, FolderActions } from "./Desk";
import { terminalTools } from "./terminalTools";
import { Management, type Board } from "./Management";
import { workerName, type WorkerTab } from "./ProjectRoom";
import { WorkerPane, WorkerTree } from "./Mission";
import { Agents, load, type AgentRun, type Profile } from "./Agents";
import { GitPanel } from "./GitPanel";
import { Overview, age, type OverviewSession } from "./Overview";
import { DailyCost } from "./DailyCost";
import { Metrics, readStatus, type StatusLine } from "./Metrics";
import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { Channel, invoke } from "@tauri-apps/api/core";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import "@fontsource/jetbrains-mono/latin-400.css";
import "@fontsource/jetbrains-mono/latin-700.css";
import "./style.css";

type Provider = "claude" | "codex";
type Project = {
  coordinator?: Profile;
  roomProject?: number;
  workerProject?: number;
  worktree?: string;
  role?: "Main" | "Project" | "Worker";
  provider?: Provider;
  manual?: boolean;
  path: string;
  name: string;
  session: string;
};
type Tab = Project & {
  hidden?: boolean;
  agent?: AgentRun;
  id: number;
  mode: "new" | "resume" | "attach" | "shell";
};
type Entry = {
  id: string;
  path: string;
  title: string;
  preview: string;
  updated: number;
  available: boolean;
};
const basename = (path: string) => path.split("/").filter(Boolean).pop() || "/";

let nextId = 1;

const defaults = {
  size: 16,
  font: '"JetBrains Mono", "Fira Code", monospace',
  theme: "Ghostty",
  ui: 120,
  left: 330,
  right: 300,
};
type Preferences = typeof defaults;
type Split = { axis: "side" | "stack"; pair: string[] };

function reorder<T>(items: T[], from: T, to: T) {
  const i = items.indexOf(from),
    j = items.indexOf(to);
  if (i < 0 || j < 0 || i === j) return items;
  const result = [...items];
  result.splice(i, 1);
  result.splice(j, 0, from);
  return result;
}

function Pane({
  id,
  path,
  active,
  session,
  mode,
  roomProject,
  workerProject,
  worktree,
  agent,
  provider = "claude",
  update,
  onMetrics,
  prefs,
  visible = active,
  box,
  activate,
  draft,
  displayed,
  setDraft,
}: Tab & {
  displayed?:Status;
  draft?:string;
  setDraft?:(value:string|undefined)=>void;
  prefs: Preferences;
  visible?: boolean;
  box?: Box;
  activate?: () => void;
  onMetrics: (id: number, data: StatusLine) => void;
  active: boolean;
  update: (id: number, status: Status) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const terminal = useRef<Terminal | null>(null);
  const appearance = useRef<(value: Preferences) => void>(() => {});
  const [status, setStatus] = useState("Starting");
  useEffect(() => {
    const node = host.current!;
    const term = new Terminal({
      fontFamily: '"JetBrains Mono", "Fira Code", monospace',
      fontSize: 16,
      lineHeight: 1,
      cursorBlink: true,
      // Ghostty's Xcode WWDC palette
      theme: {
        background: "#292c36",
        foreground: "#e7e8eb",
        cursor: "#e7e8eb",
        cursorAccent: "#292c36",
        selectionBackground: "#494d5c",
        selectionForeground: "#e7e8eb",
        black: "#494d5c",
        brightBlack: "#7f869e",
        red: "#bb383a",
        brightRed: "#bb383a",
        green: "#94c66e",
        brightGreen: "#94c66e",
        yellow: "#d28e5d",
        brightYellow: "#d28e5d",
        blue: "#8884c5",
        brightBlue: "#8884c5",
        magenta: "#b73999",
        brightMagenta: "#b73999",
        cyan: "#00aba4",
        brightCyan: "#00aba4",
        white: "#e7e8eb",
        brightWhite: "#e7e8eb",
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(node);
    const disposeTools = terminalTools(node,term);

    // WebKit can report evolving preedit text as insertText. Let xterm's
    // composition handler send the final text and skip its competing input path.
    const imeListeners = new AbortController();
    const captureIme = { capture: true, signal: imeListeners.signal };
    let composing = false;
    let committedText = "";
    let clearCommit = 0;
    function resetComposition() {
      composing = false;
      committedText = "";
      window.clearTimeout(clearCommit);
    }
    node.addEventListener("compositionstart", (event) => {
      if (event.target !== term.textarea) return;
      resetComposition();
      composing = true;
    }, captureIme);
    node.addEventListener("compositionend", (event) => {
      if (event.target !== term.textarea) return;
      resetComposition();
      committedText = event.data;
      // A companion input event for the same commit can follow compositionend.
      clearCommit = window.setTimeout(() => { committedText = ""; }, 0);
    }, captureIme);
    node.addEventListener("input", (event) => {
      const input = event as InputEvent;
      if (
        input.target === term.textarea &&
        input.inputType === "insertText" &&
        (composing || input.isComposing || (!!committedText && input.data === committedText))
      ) {
        input.stopPropagation();
      }
    }, captureIme);
    node.addEventListener("focusout", (event) => {
      if (event.target === term.textarea) resetComposition();
    }, captureIme);

    const ghostty = term.options.theme;
    appearance.current = (value) => {
      term.options.fontSize = value.size;
      term.options.fontFamily = value.font;
      term.options.theme =
        value.theme === "Ghostty"
          ? ghostty
          : value.theme === "Paper"
            ? {
                background: "#faf8f2",
                foreground: "#25282b",
                cursor: "#121417",
                selectionBackground: "#c0d6eb",
              }
            : {
                background: "#0d1117",
                foreground: "#d4deeb",
                cursor: "#a6d7ff",
                selectionBackground: "#34465c",
              };
      if (node.clientWidth) fit.fit();
    };
    appearance.current(prefs);
    terminal.current = term;
    if (node.clientWidth) fit.fit();
    let live = true;
    let ready = false;
    let timer = 0;
    let lastLine = "";
    function change(value: Status) {
      setStatus(value);
      update(id, value);
    }
    const report = (e: unknown) => {
      if (live) {
        change("Error");
        setStatus(String(e));
      }
    };
    // Inspect the rendered prompt, so stale escape sequences never count as output.
    term.onWriteParsed(() => {
      if (!live || timer || mode === "shell") return;
      timer = window.setTimeout(() => {
        timer = 0;
        if (!live) return;
        const buf = term.buffer.active;
        const lines = Array.from(
          { length: term.rows },
          (_, i) => buf.getLine(buf.baseY + i)?.translateToString(true) || "",
        )
          .filter((s) => s.trim())
          .slice(-9)
          .join("\n");
        const metrics = provider === "claude" ? readStatus(lines) : undefined;
        if (metrics && JSON.stringify(metrics) !== lastLine) {
          lastLine = JSON.stringify(metrics);
          onMetrics(id, metrics);
        }
        if (
          /do you (want to |wish to )?(allow|approve|proceed)|yes,? i trust|allow (once|this)|would you like to run the following command|permission required/i.test(
            lines,
          )
        )
          change("Permission");
        else if (
          /api error:|error: (?:failed|unexpected)|request failed:/i.test(lines)
        )
          change("Failed");
        else if (
          /esc to cancel|enter to confirm|do you want to proceed|yes,? i trust|allow (once|this)|waiting for (your )?input/i.test(
            lines,
          )
        )
          change("Waiting");
        else if (
          /esc to interrupt|ctrl.c to interrupt|thinking…|working…/i.test(lines)
        )
          change("Working");
        else change("Idle");
      }, 350);
    });
    const output = new Channel<number[]>();
    output.onmessage = (bytes) => {
      if (!live) return;
      if (bytes.length) term.write(new Uint8Array(bytes));
      else {
        ready = false;
        live = false;
        change("Ended");
      }
    };
    const dimensions = () => ({ id, rows: term.rows, cols: term.cols });
    const resize = () => {
      if (ready) invoke("resize", dimensions()).catch(report);
    };
    term.onResize(resize);
    term.onData((data) => {
      if (ready) invoke("input", { id, data }).catch(report);
    });
    term.attachCustomKeyEventHandler((e) => {
      if (
        (e.ctrlKey && e.code === "Backquote") ||
        (e.altKey && /^[1-9]$/.test(e.key)) ||
        (e.ctrlKey && e.shiftKey && ["KeyH", "KeyO", "KeyB", "KeyF", "KeyP"].includes(e.code))
      )
        return false;
      if (
        !(e.ctrlKey && e.shiftKey && e.code === "KeyC" && term.hasSelection())
      )
        return true;
      if (e.type === "keydown")
        navigator.clipboard.writeText(term.getSelection()).catch(() => {
          if (live) setStatus("Copy failed");
        });
      return false;
    });
    const observer = new ResizeObserver(() => {
      if (node.clientWidth) fit.fit();
    });
    observer.observe(node);
    const started = invoke("start", {
      launch: {
        ...dimensions(),
        path,
        key: session,
        mode,
        provider,
        agent,
        roomProject,
        workerProject,

      },
      output,
    });
    started
      .then(() => {
        if (live) {
          ready = true;
          setStatus("Connected");
          resize();
        }
      })
      .catch(report);
    return () => {
      live = ready = false;
      clearTimeout(timer);
      observer.disconnect();
      imeListeners.abort();
      resetComposition();
      terminal.current = null;
      disposeTools();
      term.dispose();
      started.then(() => invoke("stop", { id })).catch(console.error);
    };
  }, [id, path, session, mode, provider, agent, roomProject, workerProject]);
  useEffect(() => {
    if (active) terminal.current?.focus();
  }, [active]);
  useEffect(() => {
    appearance.current(prefs);
  }, [prefs.size, prefs.font, prefs.theme]);
  return (
    <section
      style={{
        ...bounds(box),
        background:
          prefs.theme === "Paper"
            ? "#faf8f2"
            : prefs.theme === "Midnight"
              ? "#0d1117"
              : undefined,
      }}
      data-selected={active}
      onPointerDown={() => {
        if (!active) activate?.();
      }}
      hidden={!visible}
      className={mode === "shell" ? "shellPane" : "claudePane"}
    >
      {draft!==undefined&&setDraft&&<div className="feedbackDraft">
        <b>Review feedback · check the session before pasting</b>
        <textarea value={draft} aria-label="Review feedback" onChange={e=>setDraft(e.target.value)}/>
        <div className="fileBar"><button disabled={!draft.trim()||["Starting","Ended","Error"].includes(status)} onClick={()=>{
          if(!terminal.current)return;
          terminal.current.paste(draft.replace(/[\x00-\x1f\x7f-\x9f]+/g," "));
          setDraft(undefined);terminal.current.focus();
        }}>Paste without sending</button><button onClick={()=>setDraft(undefined)}>Dismiss</button></div>
      </div>}
      <div ref={host} className="terminal" />
      {(mode !== "shell" || !["Starting", "Connected"].includes(status)) && (
        <footer>
          <strong>{displayed && !["Starting","Error"].includes(displayed) ? displayed : status}</strong> {worktree ?? path}
        </footer>
      )}
    </section>
  );
}

function saved<T>(key: string, fallback: T): T {
  try {
    return JSON.parse(localStorage.getItem(key) || "null") ?? fallback;
  } catch {
    return fallback;
  }
}

function App() {
  const [shells, setShells] = useState<Tab[]>([]);
  const [shellId, setShellId] = useState(0);
  const [shellOpen, setShellOpen] = useState(false);
  const [shellHeight, setShellHeight] = useState(() =>
    saved("shellHeight", 245),
  );
  const [killShell, setKillShell] = useState(false);
  const shell = shells.find((s) => s.id === shellId);
  useEffect(() => {
    localStorage.setItem("shellHeight", JSON.stringify(shellHeight));
  }, [shellHeight]);
  function addShell(directory: string) {
    const tab: Tab = {
      id: nextId++,
      session: crypto.randomUUID(),
      mode: "shell",
      path: directory,
      name: basename(directory),
    };
    setShells((prev) => [...prev, tab]);
    setShellId(tab.id);
    setShellOpen(true);
    setKillShell(false);
  }
  function toggleShell() {
    setKillShell(false);
    if (shellOpen) {
      setShellOpen(false);
      document
        .querySelector<HTMLTextAreaElement>(
          ".claudePane[data-selected=true] .xterm-helper-textarea",
        )
        ?.focus();
      return;
    }
    const directory = current?.path ?? shell?.path ?? projects[0];
    if (!directory) return;
    const existing =
      shell?.path === directory
        ? shell
        : shells.find((s) => s.path === directory);
    if (existing) {
      setShellId(existing.id);
      setShellOpen(true);
    } else addShell(directory);
  }
  function endShell() {
    const remaining = shells.filter((s) => s.id !== shellId);
    setShells(remaining);
    setShellId(remaining.at(-1)?.id ?? 0);
    setShellOpen(remaining.length > 0);
    setKillShell(false);
  }
  const [agentsOpen, setAgentsOpen] = useState(false);
  const [provider, setProvider] = useState<Provider>(() =>
    saved("provider", "claude"),
  );
  useEffect(
    () => localStorage.setItem("provider", JSON.stringify(provider)),
    [provider],
  );
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [drafts,setDrafts]=useState<Record<string,string|undefined>>(()=>saved("reviewDrafts",{}));
  useEffect(()=>{try{localStorage.setItem("reviewDrafts",JSON.stringify(drafts))}catch{setError("Draft storage full. Copy your feedback before closing.")}},[drafts]);
  function draftFor(session:string,message?:string){
    setDrafts(prev=>({...prev,[session]:message&&prev[session]?[prev[session],message].join("\n"):message}));
  }
  const [board,setBoard] = useState<Board>();
  const [styles,styleTab] = useState<Record<string,{pin?:boolean;color?:string}>>(()=>saved("tabStyles",{}));
  useEffect(()=>localStorage.setItem("tabStyles",JSON.stringify(styles)),[styles]);
  const pinnedFirst=(a:Tab,b:Tab)=>Number(!!styles[b.session]?.pin)-Number(!!styles[a.session]?.pin);
  const visibleTabs = tabs.filter(t => !t.hidden).sort(pinnedFirst);
  const [detachedMissions, setDetachedMissions] = useState<string[]>(() => saved("detachedMissions", []));
  useEffect(() => {
    localStorage.setItem("detachedMissions", JSON.stringify(detachedMissions));
  }, [detachedMissions]);
  const [workersReady, setWorkersReady] = useState(false);
  const [workers, setWorkers] = useState<WorkerTab[]>([]);
  const [selectedWorker, setSelectedWorker] = useState<WorkerTab>();
  const [hiddenMissions, setHiddenMissions] = useState<string[]>(() => saved("hiddenMissions", []));
  useEffect(() => {
    localStorage.setItem("hiddenMissions", JSON.stringify(hiddenMissions));
  }, [hiddenMissions]);
  function hideMission(id: string) {
    setHiddenMissions((ids) => [...new Set([...ids, id])]);
    if (selectedWorker?.id === id) setSelectedWorker(undefined);
  }
  const worker = workers.find((item) => item.id === selectedWorker?.id) ?? selectedWorker;
  const detachedWorkers = workers.filter(item => detachedMissions.includes(item.id));
  const attachedMissions = workers.filter(item => !detachedMissions.includes(item.id));
  const missionTabs = attachedMissions.filter((item) => !hiddenMissions.includes(item.id));
  if (worker && !missionTabs.some((item) => item.id === worker.id)) missionTabs.push(worker);
  useEffect(() => {
    let disposed = false;
    let timer = 0;
    async function refreshWorkers() {
      try {
        const items = await invoke<WorkerTab[]>("project_workers");
        if (!disposed) {setWorkers(items);setWorkersReady(true);}
      } catch (e) {
        console.warn("Worker views unavailable", e);
      } finally {
        if (!disposed) timer = window.setTimeout(refreshWorkers, 1000);
      }
    }
    void refreshWorkers();
    return () => { disposed = true; clearTimeout(timer); };
  }, []);
  function selectWorker(item: WorkerTab) {
    setDetachedMissions(ids => ids.filter(id => id !== item.id));
    setHiddenMissions((ids) => ids.filter((id) => id !== item.id));
    setCollapsed((paths) => paths.filter((p) => p !== item.path));
    setSelectedWorker(item);
    setHistory(false);
  }

  const [active, setActive] = useState(0);
  const [path, setPath] = useState("");
  const confirmation = useRef<HTMLDialogElement>(null);
  const [target, setTarget] = useState<Project | null>(null);
  const [pending, setPending] = useState(false);
  const [endError, setEndError] = useState("");
  const [choosing, setChoosing] = useState(false);
  const [error, setError] = useState("");
  const [projects, setProjects] = useState<string[]>(() =>
    saved("projects", []),
  );
  const [workspace, setWorkspace] = useState<Project[]>(() =>
    saved("workspace", []),
  );
  const [titles, setTitles] = useState<Record<string, string>>({});
  const sessionKeys = workspace
    .filter((w) => w.provider !== "codex")
    .map((w) => w.session)
    .join(",");
  useEffect(() => {
    if (!sessionKeys) {
      setTitles({});
      return;
    }
    let disposed = false;
    let timer = 0;
    async function refreshTitles() {
      try {
        const next = await invoke<Record<string, string>>("session_titles", {
          sessions: sessionKeys.split(","),
        });
        if (!disposed) setTitles(next);
      } catch (e) {
        console.warn("Claude titles unavailable", e);
      } finally {
        if (!disposed) timer = window.setTimeout(refreshTitles, 3000);
      }
    }
    refreshTitles();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [sessionKeys]);

  // Older workspaces saved names without recording whether they were edited.
  function isManual(t: Project) {
    return t.manual ?? (t.name !== basename(t.path) && !!t.name);
  }
  function label(t: Project) {
    if (t.provider === "codex")
      return isManual(t) ? t.name : "Codex · " + basename(t.path);
    return (
      (isManual(t) ? t.name : titles[t.session]) || t.name || basename(t.path)
    );
  }
  const [live, setLive] = useState<string[]>([]);
  const [metrics, setMetrics] = useState<Record<number, StatusLine>>({});
  const [screen, setScreen] = useState<Record<number, Status>>({});
  const [history, setHistory] = useState(false);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<Entry[]>([]);
  const [busy, setBusy] = useState(false);
  const [refresh, reload] = useState(0);
  const current = tabs.find((t) => t.id === active);

  const [layouts,setLayouts]=useState<Layouts>(()=>{
    const old=saved<Split|null>("split",null);
    const path=workspace.find(t=>t.session===old?.pair?.[0])?.path;
    return restore(saved("paneLayouts",path&&old?{[path]:{axis:old.axis,ratio:.5,first:old.pair[0],second:old.pair[1]}}:{}));
  });
  const [axis,setAxis]=useState<Axis>("side");
  const [splitTarget,setSplitTarget]=useState("");
  const splitDialog=useRef<HTMLDialogElement>(null);
  useEffect(()=>{
    try{localStorage.setItem("paneLayouts",JSON.stringify(layouts));localStorage.removeItem("split")}
    catch{setError("Layout storage unavailable.")}
  },[layouts]);
  const layoutPath=current?(Object.keys(layouts).find(path=>leaves(layouts[path]).includes(current.session))??current.path):"";
  const stored=layouts[layoutPath];
  const tree=stored&&current&&leaves(stored).includes(current.session)?stored:current?.session??"";
  const shown=keep(tree,key=>visibleTabs.some(t=>t.session===owner(key)))??"";
  const {panes,bars}=geometry(shown);
  const split=typeof shown!=="string";
  const keysInTree=leaves(tree);
  const origin=panes.has(splitTarget)?splitTarget:current?.session??"";
  const sourceTab=visibleTabs.find(t=>t.session===owner(origin))??current;
  function paneLabel(id:string){
    const tab=tabs.find(t=>t.session===owner(id))??workspace.find(t=>t.session===owner(id));
    return (id.startsWith("files:")?"Files · ":id.startsWith("diff:")?"Diff · ":"")+(tab?label(tab):id.slice(0,8));
  }
  function showSplit(){
    if(!current||history||worker)return;
    setSplitTarget(current.session);setAxis(typeof shown==="string"?"side":shown.axis);
    splitDialog.current?.showModal();
  }
  function saveLayout(next:Tree|undefined){
    setLayouts(prev=>{
      const result={...prev};
      if(!next||typeof next==="string") delete result[layoutPath];
      else result[layoutPath]=next;
      return result;
    });
  }
  function addPane(id:string){
    if(!origin||!id)return;
    const next=divide(tree,origin,id,axis);
    saveLayout(next);
    splitDialog.current?.close();
  }
  function removePane(id:string){
    const remaining=keep(tree,k=>k!==id&&owner(k)!==id);
    saveLayout(remaining);
    if(current?.session===id&&remaining){
      const tab=visibleTabs.find(t=>leaves(remaining).includes(t.session));
      if(tab)select(tab);
    }
  }
  const background = workspace.filter(
    (w) => !tabs.some((t) => t.session === w.session),
  );
  const [pollError, setPollError] = useState("");
  const [initialized, setInitialized] = useState(false);
  const known = initialized && !pollError;
  const detached = background.filter((w) => known && live.includes(w.session));
  const [activity, setActivity] = useState<Record<string, Signal>>(
    {},
  );
  const [clock, tick] = useState(Date.now);
  useEffect(() => {
    let disposed = false,
      timer = 0;
    async function poll() {
      try {
        const result =
          await invoke<Record<string, Signal>>("activity");
        if (!disposed) {
          setActivity(result);
          tick(Date.now());
        }
      } catch {
        if (!disposed) setActivity({});
      } finally {
        if (!disposed) timer = window.setTimeout(poll, 2000);
      }
    }
    poll();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, []);
  const [overview, setOverview] = useState(false);
  const [reviewRequest, requestReview] = useState<{ project: number;memory?:boolean }>();
  // Sessions that finished or failed while the user was looking elsewhere.
  const [unseen, setUnseen] = useState<Record<string, number>>(() =>
    saved("unseen", {}),
  );
  useEffect(() => {
    localStorage.setItem("unseen", JSON.stringify(unseen));
  }, [unseen]);
  const previous = useRef(new Map<string, { state: Status; since: number }>());
  const states: Record<number, Status> = {};
  const tracked = new Map<string, { state: Status; since: number }>();
  for (const w of workspace) {
    const t = tabs.find((tab) => tab.session === w.session);
    if (!t && !live.includes(w.session)) continue;
    const raw = t ? screen[t.id] : undefined;
    const [signal, at] = activity[w.session] ?? ["", 0];
    const prev = previous.current.get(w.session);
    const state = sessionState(raw,activity[w.session],prev,clock);
    if (t) states[t.id] = state;
    const since =
      prev?.state === state
        ? prev.since
        : at && (signal.includes("wait") || signal.includes("permission"))
          ? Math.min(at, Date.now())
          : Date.now();
    tracked.set(w.session, { state, since });
  }
  const waiting = workspace
    .filter((w) =>
      ["Waiting", "Permission"].includes(tracked.get(w.session)?.state ?? ""),
    )
    .sort(
      (a, b) => tracked.get(a.session)!.since - tracked.get(b.session)!.since,
    );
  const finished = workspace
    .filter((w) => unseen[w.session] && !waiting.includes(w))
    .sort((a, b) => unseen[a.session] - unseen[b.session]);
  const attention = [...waiting, ...finished];
  function watching(key: string) {
    return (
      document.hasFocus() &&
      !history &&
      !overview &&
      !worker && panes.has(key)
    );
  }
  useEffect(() => {
    const next = { ...unseen };
    for (const [key, { state }] of tracked) {
      const prev = previous.current.get(key)?.state;
      if (prev !== state) {
        if (state === "Working") delete next[key];
        if (prev && ["Completed", "Failed", "Error"].includes(state))
          next[key] = Date.now();
      }
    }
    for (const key of Object.keys(next))
      if (watching(key) || !workspace.some((w) => w.session === key))
        delete next[key];
    if (JSON.stringify(next) !== JSON.stringify(unseen)) setUnseen(next);
    previous.current = tracked;
  });
  function jump() {
    const next = attention.find((w) => w.session !== current?.session);
    if (next) open(next.path, next.session, next.name);
  }
  const summaries: OverviewSession[] = workspace
    .filter((w) => tracked.has(w.session))
    .map((w) => {
      const { state, since } = tracked.get(w.session)!;
      const attached = tabs.some((t) => t.session === w.session);
      return {
        key: w.session,
        name: label(w),
        path: w.path,
        codex: w.provider === "codex",
        role: w.role,
        state: !attached && state === "Starting" ? "Detached" : state,
        since,
        unseen: unseen[w.session],
      };
    });
  const manager = useRef<HTMLDialogElement>(null);
  const [collapsed, setCollapsed] = useState<string[]>(() =>
    saved("collapsedProjects", []),
  );
  useEffect(() => {
    localStorage.setItem("collapsedProjects", JSON.stringify(collapsed));
  }, [collapsed]);
  const [folded, setFolded] = useState(() => saved("sidebarFolded", false));
  useEffect(() => {
    localStorage.setItem("sidebarFolded", JSON.stringify(folded));
  }, [folded]);

  function showWorkspace() {
    manager.current?.showModal();
  }

  function requestEnd(project: Project) {
    setTarget(project);
    setEndError("");
    confirmation.current?.showModal();
  }

  async function endSession() {
    if (!target || pending) return;
    setPending(true);
    setEndError("");
    const key = target.session;
    try {
      await invoke("end_session", { key });
      setWorkspace((prev) => prev.filter((w) => w.session !== key));
      setLive((prev) => prev.filter((id) => id !== key));
      const tab = tabs.find((t) => t.session === key);
      if (tab) removeTab(tab);
      confirmation.current?.close();
    } catch (e) {
      setEndError(String(e));
    } finally {
      setPending(false);
    }
  }

  useEffect(() => {
    if (!initialized || pollError) return;
    localStorage.setItem(
      "visibleTabs",
      JSON.stringify(tabs.map((t) => t.session)),
    );
    localStorage.setItem("hiddenTabs", JSON.stringify(tabs.filter(t => t.hidden).map(t => t.session)));
    localStorage.setItem("selected", JSON.stringify(current?.session || ""));
    document
      .querySelector('nav .tab:has(button[aria-pressed="true"])')
      ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [tabs, active, initialized, history, pollError, worker?.id]);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    localStorage.setItem("projects", JSON.stringify(projects));
  }, [projects]);
  useEffect(() => {
    localStorage.setItem("workspace", JSON.stringify(workspace));
  }, [workspace]);
  useEffect(() => {
    let initial = true;
    let polling = false;
    const poll = () => {
      if (polling) return;
      polling = true;
      invoke<string[]>("running")
        .then((ids) => {
          setPollError("");
          setLive(ids);
          if (!initial) return;
          initial = false;
          const previous = saved<string[]>("visibleTabs", []);
          const hidden = saved<string[]>("hiddenTabs", []);
          const restored = previous.flatMap((session) => {
            const item = workspace.find((w) => w.session === session);
            return item && ids.includes(session)
              ? [{ ...item, hidden: hidden.includes(session), id: nextId++, mode: "attach" as const }]
              : [];
          });
          if (restored.length) {
            setTabs((prev) => (prev.length ? prev : restored));
            const selected =
              restored.find((t) => !t.hidden && t.session === saved("selected", "")) ||
              restored.find(t => !t.hidden);
            if (selected) {
              setActive((prev) => prev || selected.id);
              setPath((prev) => prev || selected.path);
            }
          }
          setInitialized(true);
        })
        .catch((e) => setPollError(String(e)))
        .finally(() => {
          polling = false;
        });
    };
    poll();
    const timer = setInterval(poll, 5000);
    return () => clearInterval(timer);
  }, []);
  useEffect(() => {
    if (!history) {
      setResults([]);
      return;
    }
    input.current?.focus();
    let valid = true;
    setBusy(true);
    const timer = setTimeout(
      () =>
        invoke<Entry[]>("history", { query })
          .then((rows) => {
            if (valid) setResults(rows);
          })
          .catch((e) => {
            if (valid) {
              setError(String(e));
              setResults([]);
            }
          })
          .finally(() => {
            if (valid) setBusy(false);
          }),
      200,
    );
    return () => {
      valid = false;
      clearTimeout(timer);
    };
  }, [query, history, refresh]);

  function select(tab: Tab) {
    if (tab.hidden) setTabs(prev => prev.map(t => t.id === tab.id ? {...t, hidden: false} : t));
    setSelectedWorker(undefined);
    if (active === tab.id && !history) {
      document
        .querySelector<HTMLTextAreaElement>(
          ".claudePane[data-selected=true] .xterm-helper-textarea",
        )
        ?.focus();
    }
    if (shellOpen && current?.path !== tab.path) {
      const existing = shells.find((s) => s.path === tab.path);
      if (existing) setShellId(existing.id);
      else setShellOpen(false);
      setKillShell(false);
    }
    setActive(tab.id);
    setPath(tab.path);
    setHistory(false);
    setError("");
  }
  function open(
    directory: string,
    previousId?: string,
    name = basename(directory),
    requested: Provider = provider,
    agent?: AgentRun,
    mainProject?: number,
    chat?: { project: number; worktree: string },
  ) {
    const session = previousId ?? crypto.randomUUID();
    const existing = tabs.find((t) => t.session === session);
    if (existing && !["Ended", "Error"].includes(states[existing.id]))
      return select(existing);
    const prior = workspace.find((w) => w.session === session);
    const selectedProvider =
      prior?.provider ?? (previousId && !mainProject && !chat ? "claude" : requested);
    const coordinator = prior?.coordinator;
    const roomProject = prior?.roomProject ?? mainProject;
    const workerProject = prior?.workerProject ?? chat?.project;
    const worktree = prior?.worktree ?? chat?.worktree;
    const manual = prior ? isManual(prior) : !!roomProject || !!workerProject;
    if (prior && manual) name = prior.name;
    const role = workerProject ? "Worker" : coordinator || roomProject
      ? "Main"
      : agent
        ? agent.delegate
          ? "Main"
          : "Project"
        : prior?.role;
    const tab: Tab = {
      coordinator,
      roomProject,
      workerProject,
      worktree,
      agent,
      role,
      provider: selectedProvider,
      manual,
      id: nextId++,
      path: directory,
      name,
      session,
      // Main uses tmux new-session -A to resolve liveness at launch. The last
      // poll may still list a session which has since stopped.
      mode: roomProject ? "new" : live.includes(session) ? "attach" : previousId ? "resume" : "new",
    };
    setTabs((prev) => [...prev.filter((t) => t.session !== session), tab]);
    setProjects((prev) =>
      [directory, ...prev.filter((p) => p !== directory)].slice(0, 30),
    );
    setWorkspace((prev) => [
      ...prev.filter((w) => w.session !== session),
      {
        path: directory,
        name,
        session,
        manual,
        coordinator,
        roomProject,
        workerProject,
        worktree,
        role,
        provider: selectedProvider,
      },
    ]);
    select(tab);
  }
  async function chooseProject() {
    setChoosing(true);
    setError("");
    try {
      const directory = await invoke<string | null>("choose_project");
      if (directory) open(directory);
    } catch (e) {
      setError(String(e));
    } finally {
      setChoosing(false);
    }
  }
  useEffect(() => {
    function shortcuts(e: KeyboardEvent) {
      if (e.ctrlKey && e.shiftKey && e.code === "KeyK") {
        if (overview || !document.querySelector("dialog[open]")) {
          e.preventDefault();
          if (!e.repeat) setOverview(!overview);
        }
        return;
      }
      if (document.querySelector("dialog[open]")) return;
      if (e.ctrlKey && e.code === "Backquote") {
        e.preventDefault();
        if (!e.repeat) toggleShell();
        return;
      }
      if (e.altKey && /^[1-9]$/.test(e.key) && visibleTabs[Number(e.key) - 1]) {
        e.preventDefault();
        select(visibleTabs[Number(e.key) - 1]);
      }
      if (e.key === "Escape" && history) setHistory(false);
      if (!e.ctrlKey || !e.shiftKey) return;
      if (e.code === "KeyB") {
        e.preventDefault();
        if (!e.repeat) setFolded((prev) => !prev);
      }
      if (e.code === "KeyJ") {
        e.preventDefault();
        if (!e.repeat) jump();
      }
      if (e.code === "KeyO" && !choosing) {
        e.preventDefault();
        chooseProject();
      }
      if (e.code === "KeyH") {
        e.preventDefault();
        setHistory(true);
        input.current?.focus();
      }
    }
    window.addEventListener("keydown", shortcuts, true);
    return () => window.removeEventListener("keydown", shortcuts, true);
  });
  function update(id: number, status: Status) {
    setScreen((prev) =>
      prev[id] === status ? prev : { ...prev, [id]: status },
    );
  }
  const tabMenu = useRef<HTMLDialogElement>(null);
  const [menuTarget, setMenuTarget] = useState<Tab | WorkerTab>();
  function contextMenu(event: React.MouseEvent, item: Tab | WorkerTab) {
    event.preventDefault();
    const menu = tabMenu.current!;
    setMenuTarget(item);
    menu.style.left = Math.max(0, Math.min(event.clientX, window.innerWidth - 250)) + "px";
    menu.style.top = Math.max(0, Math.min(event.clientY, window.innerHeight - 300)) + "px";
    menu.showModal();
  }
  function hideTab(tab: Tab) {
    setTabs(prev => prev.map(t => t.id === tab.id ? {...t, hidden: true} : t));
    selectNeighbor(tab);
  }
  function detach(tab: Tab) {
    setLive((prev) =>
      prev.includes(tab.session) ? prev : [...prev, tab.session],
    );
    removeTab(tab);
  }

  function removeTab(tab: Tab) {
    setTabs((prev) => prev.filter((t) => t.id !== tab.id));
    selectNeighbor(tab);
  }
  function selectNeighbor(tab: Tab) {
    if (active !== tab.id) return;
    const index = visibleTabs.findIndex(t => t.id === tab.id);
    const next = visibleTabs[index + 1] ?? visibleTabs[index - 1];
    setActive(next?.id ?? 0);
    if (next) {
      setPath(next.path);
      if (shellOpen && shell?.path !== next.path) {
        const match = shells.find((s) => s.path === next.path);
        if (match) setShellId(match.id);
        else setShellOpen(false);
      }
    }
  }
  const removal = useRef<HTMLDialogElement>(null);
  const [removing, setRemoving] = useState("");
  const [closingProject, setClosingProject] = useState(false);
  const [removalError, setRemovalError] = useState("");
  async function removeProject(folder: string) {
    if (closingProject) return;
    setClosingProject(true);
    setRemovalError("");
    // Use the saved keys too. A detached session may predate the latest tmux poll.
    const keys = new Set(
      [...workspace, ...tabs].filter((w) => w.path === folder).map((w) => w.session),
    );
    const results = await Promise.allSettled(
      [...keys].map((key) => invoke("end_session", { key })),
    );
    setClosingProject(false);
    const failure = results.find((result) => result.status === "rejected");
    if (failure) {
      setRemovalError(`Some sessions could not be closed. The project is still listed. Retry removal. ${failure.reason}`);
      return;
    }
    const rest = tabs.filter((t) => t.path !== folder);
    setLive((prev) => prev.filter((key) => !keys.has(key)));
    setWorkspace((prev) => prev.filter((w) => w.path !== folder));
    setTabs(rest);
    setLayouts(prev=>{
      const result:Layouts={};
      for(const [path,layout] of Object.entries(prev)){
        const remaining=keep(layout,id=>!keys.has(owner(id)));
        if(remaining&&typeof remaining!=="string")result[path]=remaining;
      }
      return result;
    });
    // Shell panes own their PTYs directly. Unmounting closes them.
    setShells((prev) => prev.filter((s) => s.path !== folder));
    if (shell?.path === folder) {
      setShellId(0);
      setShellOpen(false);
      setKillShell(false);
    }
    if (worker?.path === folder) setSelectedWorker(undefined);
    if (current?.path === folder) {
      const next = rest.find(t => !t.hidden);
      if (next) select(next);
      else {
        setActive(0);
        setPath("");
      }
    }
    const without = (prev: string[]) => prev.filter((p) => p !== folder);
    setProjects(without);
    setPinned(without);
    setOrder(without);
    setCollapsed(without);
    removal.current?.close();
  }
  function badge(t: Tab) {
    const status = states[t.id] || "Starting";
    return (
      <small className={status} title={status}>
        <i aria-hidden="true" />
        <span>{status}</span>
      </small>
    );
  }
  const launcher = useRef<HTMLDialogElement>(null);
  const [details, setDetails] = useState(() =>
    saved("sessionDetails", window.innerWidth >= 1100),
  );
  useEffect(() => {
    localStorage.setItem("sessionDetails", JSON.stringify(details));
  }, [details]);
  function newSession() {
    setPath(current?.path || projects[0] || "");
    launcher.current?.showModal();
  }
  function shortcut(t: Tab) {
    if (t.hidden) return <kbd>Hidden</kbd>;
    const n = visibleTabs.indexOf(t) + 1;
    return n <= 9 ? <kbd>Alt {n}</kbd> : null;
  }
  function projectSessions(folder: string) {
    const group = tabs.filter((t) => t.path === folder).sort(pinnedFirst);
    const assigned = attachedMissions.filter((item) => item.path === folder);
    const sessionButton = (t: Tab) => (
      <button style={{borderLeft:styles[t.session]?.color && "3px solid "+styles[t.session].color}} className={t.workerProject ? "item workerChat" : "item"}
        onContextMenu={event => contextMenu(event, t)}
        title={label(t)} aria-pressed={!history && !worker && active === t.id}
        onClick={() => select(t)}>
        {badge(t)}
        <span>{styles[t.session]?.pin && "◆ "}{label(t)}{!titles[t.session] && !isManual(t) && t.name === basename(t.path) ? ` · ${t.id}` : ""}</span>
        {shortcut(t)}
        {activity[t.session]?.[2] && states[t.id]==="Working" && <small className="toolStep">{activity[t.session][2]}</small>}
      </button>
    );
    const tree = (
      <WorkerTree items={assigned} selected={history ? undefined : worker?.id}
        chatTab={(id) => {
          const t = group.find((tab) => tab.workerProject && tab.session === id);
          return t && sessionButton(t);
        }}
        select={selectWorker} contextMenu={contextMenu} />
    );
    return (
      <>
        {group.map((t) => {
          if (t.workerProject && assigned.some((item) => item.id === t.session)) return null;
          return (
            <div key={t.id}>
              {sessionButton(t)}
              {t.roomProject && tree}
            </div>
          );
        })}
        {!!assigned.length && !group.some((t) => t.roomProject) && (
          <>
            <div className="workerGroup">Main</div>
            {tree}
          </>
        )}
      </>
    );
  }
  const [prefs, setPrefs] = useState<Preferences>(() => {
    const stored = saved<Partial<Preferences>>("appearance", {});
    // Panel widths saved before interface scaling are too narrow for it.
    if (!stored.ui) {
      delete stored.left;
      delete stored.right;
    }
    return { ...defaults, ...stored };
  });
  useEffect(() => {
    document.documentElement.style.setProperty("--ui", String(prefs.ui / 100));
  }, [prefs.ui]);
  const preferences = useRef<HTMLDialogElement>(null);
  const [pinned, setPinned] = useState<string[]>(() => saved("pinned", []));
  const [order, setOrder] = useState<string[]>(() => saved("projectOrder", []));
  useEffect(() => {
    localStorage.setItem("appearance", JSON.stringify(prefs));
  }, [prefs]);
  useEffect(() => {
    localStorage.setItem("pinned", JSON.stringify(pinned));
  }, [pinned]);
  useEffect(() => {
    localStorage.setItem("projectOrder", JSON.stringify(order));
  }, [order]);
  const available = [
    ...new Set([...tabs.map((t) => t.path), ...projects, ...pinned]),
  ];
  const folders = [
    ...new Set([...order.filter((p) => available.includes(p)), ...available]),
  ].sort((a, b) => Number(pinned.includes(b)) - Number(pinned.includes(a)));
  function resizer(edge: "left" | "right") {
    function resize(width: number) {
      setPrefs((p) => ({ ...p, [edge]: Math.max(204, Math.min(640, width)) }));
    }
    return (
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label={"Resize " + edge + " panel"}
        tabIndex={0}
        className={"grip " + edge}
        onKeyDown={(e) => {
          if (["ArrowLeft", "ArrowRight"].includes(e.code)) {
            e.preventDefault();
            resize(
              prefs[edge] +
                (e.code === "ArrowLeft" ? -10 : 10) *
                  (edge === "left" ? 1 : -1),
            );
          }
        }}
        onPointerDown={(e) => {
          e.preventDefault();
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          if (e.currentTarget.hasPointerCapture(e.pointerId))
            resize(edge === "left" ? e.clientX : window.innerWidth - e.clientX);
        }}
      />
    );
  }
  function drag(kind: string, key: string, drop: (from: string) => void) {
    return {
      draggable: true,
      onDragStart: (e: React.DragEvent) => {
        e.dataTransfer.setData("text/plain", kind + ":" + key);
        e.dataTransfer.effectAllowed = "move";
      },
      onDragOver: (e: React.DragEvent) => e.preventDefault(),
      onDrop: (e: React.DragEvent) => {
        e.preventDefault();
        const data = e.dataTransfer.getData("text/plain");
        if (data.startsWith(kind + ":")) drop(data.slice(kind.length + 1));
      },
    };
  }
  return (
    <>
      {agentsOpen && (
        <Agents
          folder={current?.path || projects[0] || ""}
          close={() => setAgentsOpen(false)}
          start={(dir, agent) => {
            setAgentsOpen(false);
            open(dir, undefined, basename(dir), agent.profile.provider, agent);
          }}
        />
      )}
      <Overview
        visible={overview}
        close={() => setOverview(false)}
        sessions={summaries}
        folders={pinned}
        openSession={(key) => {
          const w = workspace.find((item) => item.session === key);
          setOverview(false);
          if (w) open(w.path, w.session, w.name);
        }}
        newSession={(dir) => {
          setOverview(false);
          open(dir);
        }}
        review={(project) => {
          setOverview(false);
          requestReview({ project });
        }}
      />
      <dialog
        ref={removal}
        aria-labelledby="remove-title"
        onCancel={(event) => { if (closingProject) event.preventDefault(); }}
      >
        <h2 id="remove-title">Remove {basename(removing)} from the sidebar?</h2>
        <p>
          {removing}
          <br />
          This ends all Dashboard terminal sessions for this folder, including
          detached sessions and shells. Running commands will stop and unsaved
          input may be lost. Files and saved conversations stay on disk.
        </p>
        {removalError && <p role="alert">{removalError}</p>}
        <div className="row">
          <button disabled={closingProject} onClick={() => removal.current?.close()}>Cancel</button>
          <button className="danger" disabled={closingProject} onClick={() => removeProject(removing)}>
            {closingProject ? "Closing sessions…" : "Close sessions and remove"}
          </button>
        </div>
      </dialog>
      <dialog ref={preferences} className="prefs">
        <div className="row">
          <h2>Appearance</h2>
          <button onClick={() => preferences.current?.close()}>Done</button>
        </div>
        <label>
          Interface size · {prefs.ui}%
          <input
            type="range"
            aria-label="Interface size"
            min="90"
            max="160"
            step="5"
            value={prefs.ui}
            onChange={(e) => setPrefs({ ...prefs, ui: +e.target.value })}
          />
        </label>
        <label>
          Terminal font
          <select
            value={prefs.font}
            onChange={(e) => setPrefs({ ...prefs, font: e.target.value })}
          >
            <option value={defaults.font}>JetBrains Mono</option>
            <option value='"Fira Code", monospace'>Fira Code</option>
            <option value="monospace">System monospace</option>
          </select>
        </label>
        <label>
          Terminal size · {prefs.size}px
          <input
            type="range"
            min="11"
            max="24"
            value={prefs.size}
            onChange={(e) => setPrefs({ ...prefs, size: +e.target.value })}
          />
        </label>
        <label>
          Terminal theme
          <select
            value={prefs.theme}
            onChange={(e) => setPrefs({ ...prefs, theme: e.target.value })}
          >
            {["Ghostty", "Midnight", "Paper"].map((t) => (
              <option key={t}>{t}</option>
            ))}
          </select>
        </label>
        <button onClick={() => setPrefs(defaults)}>Reset appearance</button>
      </dialog>
      <dialog ref={splitDialog} className="prefs">
        <div className="row">
          <h2>Split terminal</h2>
          <button onClick={() => splitDialog.current?.close()}>Cancel</button>
        </div>
        <div className="ranges">
          <button
            aria-pressed={axis === "side"}
            onClick={() => setAxis("side")}
          >
            Side by side
          </button>
          <button
            aria-pressed={axis === "stack"}
            onClick={() => setAxis("stack")}
          >
            Stacked
          </button>
        </div>
        <label>Split this pane
          <select value={origin} onChange={e=>setSplitTarget(e.target.value)}>
            {[...panes.keys()].map(key=><option key={key} value={key}>{paneLabel(key)}</option>)}
          </select>
        </label>
        <p>Place another pane {axis==="side"?"to the right":"below"}. Drag the divider to resize.</p>
        {sourceTab&&<div className="ranges">
          <button disabled={keysInTree.includes("files:"+sourceTab.session)} onClick={()=>addPane("files:"+sourceTab.session)}>Files &amp; preview</button>
          <button disabled={keysInTree.includes("diff:"+sourceTab.session)} onClick={()=>addPane("diff:"+sourceTab.session)}>Git diff</button>
        </div>}
        {visibleTabs.filter(t=>t.session!==origin&&(!keysInTree.includes(t.session)||keysInTree.length===2)).map(t=>(
          <button className="recent" key={t.id}
            disabled={Object.entries(layouts).some(([path,layout])=>path!==layoutPath&&leaves(layout).includes(t.session))}
            onClick={()=>addPane(t.session)}>
            {label(t)}<span>{t.path}</span>
          </button>
        ))}
        {visibleTabs.length<2&&<button onClick={()=>{splitDialog.current?.close();newSession()}}>New session…</button>}
        {typeof tree!=="string"&&<div className="ranges">
          {(owner(origin)!==origin||[...panes.keys()].some(k=>k!==origin&&owner(k)===k))&&
            <button onClick={()=>{removePane(origin);splitDialog.current?.close()}}>Remove pane</button>}
          <button onClick={()=>{saveLayout(undefined);splitDialog.current?.close()}}>Return to one pane</button>
        </div>}
        <small>Layout and split drafts are saved locally. A new layout replaces this project's previous layout.</small>
      </dialog>
      <dialog ref={launcher} aria-labelledby="launch-title">
        <div className="row">
          <h2 id="launch-title">New session</h2>
          <button onClick={() => launcher.current?.close()}>Cancel</button>
        </div>
        <div className="ranges" aria-label="Default CLI">
          <button
            aria-pressed={provider === "claude"}
            onClick={() => setProvider("claude")}
          >
            Claude Code
          </button>
          <button
            aria-pressed={provider === "codex"}
            onClick={() => setProvider("codex")}
          >
            Codex CLI
          </button>
        </div>
        <p>
          Choose a project folder. This CLI will also be used for Open folder
          and project + buttons.
        </p>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            launcher.current?.close();
            open(path);
          }}
        >
          <button
            type="button"
            disabled={choosing}
            onClick={() => {
              launcher.current?.close();
              chooseProject();
            }}
          >
            Browse…
          </button>
          <input
            required
            pattern="/.*"
            aria-label="Project directory"
            value={path}
            onChange={(e) => setPath(e.target.value)}
            placeholder="/home/user/project"
          />
          <button
            className="primary"
            disabled={!path.startsWith("/") || choosing}
          >
            Start {provider === "codex" ? "Codex" : "Claude"}
          </button>
        </form>
        {projects.length > 0 && (
          <>
            <h3>Recent projects</h3>
            {projects.slice(0, 6).map((dir) => (
              <button
                key={dir}
                className="recent"
                title={dir}
                onClick={() => {
                  launcher.current?.close();
                  open(dir);
                }}
              >
                <b>{basename(dir)}</b>
                <span>{dir}</span>
              </button>
            ))}
          </>
        )}
      </dialog>
      <dialog ref={tabMenu} aria-label="Tab actions" className="tabMenu"
        onClick={e => { if (e.target === e.currentTarget) tabMenu.current?.close(); }}>
        {menuTarget && <>
          <button onClick={() => {
            tabMenu.current?.close();
            if ("session" in menuTarget) {
              if (menuTarget.hidden) select(menuTarget);
              else hideTab(menuTarget);
            } else if (hiddenMissions.includes(menuTarget.id)) selectWorker(menuTarget);
            else hideMission(menuTarget.id);
          }}>{("session" in menuTarget ? menuTarget.hidden : hiddenMissions.includes(menuTarget.id)) ? "Show tab" : "Hide tab"}</button>
          <button disabled={"session" in menuTarget && ["Ended","Error"].includes(states[menuTarget.id])}
            onClick={() => {
              tabMenu.current?.close();
              if ("session" in menuTarget) detach(menuTarget);
              else {
                setDetachedMissions(ids => [...new Set([...ids, menuTarget.id])]);
                hideMission(menuTarget.id);
              }
            }}>Detach</button>
          {"session" in menuTarget && <>
            <button onClick={()=>{
              styleTab({...styles,[menuTarget.session]:{...styles[menuTarget.session],pin:!styles[menuTarget.session]?.pin}});
              tabMenu.current?.close();
            }}>{styles[menuTarget.session]?.pin?"Unpin session":"Pin session"}</button>
            <div className="swatches">{["","#ef967e","#f1c967","#78d2aa","#80bafa","#bb98f0"].map(color=>
              <button key={color} title={color||"Clear color"} style={{background:color||"var(--line)"}} onClick={()=>{
                styleTab({...styles,[menuTarget.session]:{...styles[menuTarget.session],color}});
                tabMenu.current?.close();
              }}>{color?"":"×"}</button>)}</div>
            <FolderActions path={menuTarget.worktree??menuTarget.path}/>
          </>}
          <small>{"session" in menuTarget ? "Reattach from Workspace." : "Work continues. Reattach from Workspace or Missions."}</small>
        </>}
      </dialog>
      <dialog ref={manager} aria-labelledby="workspace-title">
        <div className="row">
          <h2 id="workspace-title">Workspace</h2>
          <button onClick={() => manager.current?.close()}>Done</button>
        </div>
        <p>
          {pollError && (
            <strong>
              {pollError} Retrying…
              <br />
            </strong>
          )}
          Right-click a tab or sidebar agent to detach. Hidden tabs stay connected.
        </p>
        {!!detachedWorkers.length && <>
          <h3>Detached missions</h3>
          {detachedWorkers.map(item => (
            <div className="sessionRow detachedMission" key={item.id}>
              <div><b>{workerName(item)}</b> · {item.state.replaceAll("_", " ")}<p>{item.task}</p></div>
              <button onClick={() => { manager.current?.close(); selectWorker(item); }}>Reattach</button>
            </div>
          ))}
          <h3>Terminal sessions</h3>
        </>}
        {detached.length > 1 && (
          <button
            onClick={() => {
              manager.current?.close();
              detached.forEach((w) => open(w.path, w.session, w.name));
            }}
          >
            Reattach all terminals ({detached.length})
          </button>
        )}
        {!workspace.length && !detachedWorkers.length && <p>Open a folder to add your first session.</p>}
        {[
          ...background,
          ...workspace.filter((w) => tabs.some((t) => t.session === w.session)),
        ].map((w) => {
          const tab = tabs.find((t) => t.session === w.session);
          const visible = tab && !["Ended", "Error"].includes(states[tab.id]);
          const running = live.includes(w.session);
          return (
            <div className="sessionRow" key={w.session}>
              <div>
                <b>{label(w)}</b>{" "}
                {visible ? (
                  badge(tab)
                ) : (
                  <small>
                    {!known
                      ? "Status unavailable"
                      : running
                        ? "Detached"
                        : "Stopped"}
                  </small>
                )}
                <p>
                  {w.path} · {w.session.slice(0, 8)}
                </p>
              </div>
              <button
                disabled={!visible && !known}
                onClick={() => {
                  manager.current?.close();
                  open(w.path, w.session, w.name);
                }}
              >
                {visible
                  ? tab.hidden ? "Show tab" : "Switch"
                  : running
                    ? "Reattach"
                    : !w.workerProject && w.provider === "codex"
                      ? "Pick thread"
                      : "Resume"}
              </button>
              {visible && tab.hidden && <small>Hidden tab</small>}
              {!tab && known && running && (
                <button onClick={() => requestEnd(w)}>End…</button>
              )}
              {!tab && known && !running && (
                <button
                  title="Remove this shortcut only"
                  onClick={() =>
                    setWorkspace((prev) =>
                      prev.filter((v) => v.session !== w.session),
                    )
                  }
                >
                  Forget
                </button>
              )}
            </div>
          );
        })}
        <p>
          Resume requires saved conversation history. Ending a session stops its
          running commands.
        </p>
      </dialog>
      <dialog
        ref={confirmation}
        aria-labelledby="end-title"
        aria-describedby="end-description"
        onCancel={(e) => {
          if (pending) e.preventDefault();
        }}
      >
        <h2 id="end-title">End session?</h2>
        <p id="end-description">
          <b>{target && label(target)}</b> · {target?.path}
          <br />
          This stops the CLI and any running commands.
        </p>
        {endError && <p role="alert">{endError}</p>}
        <div className="row">
          <button
            disabled={pending}
            onClick={() => confirmation.current?.close()}
          >
            Cancel
          </button>
          <button className="danger" disabled={pending} onClick={endSession}>
            {pending ? "Ending…" : "End session"}
          </button>
        </div>
      </dialog>
      {pollError && <div role="alert">{pollError} Retrying…</div>}
      {error && (
        <div className="row" role="alert">
          <span>{error}</span>
          <button onClick={() => setError("")}>Dismiss</button>
        </div>
      )}
      <div className="layout">
        <div
          id="sidebar"
          className="sidebar"
          style={{ width: "min(" + prefs.left + "px, 45vw)" }}
          hidden={folded}
        >
          {resizer("left")}
          <div className="brand">
            <svg
              width="22"
              height="22"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="m4 6 6 6-6 6m9 0h7" />
            </svg>
            Agent Dashboard
          </div>
          <button
            className="action"
            title="All projects at a glance (Ctrl+Shift+K)"
            onClick={() => setOverview(true)}
          >
            <span>▤</span>Overview
            <kbd className={attention.length ? "pending" : ""}>
              {attention.length ? attention.length + " new" : "⇧ Ctrl K"}
            </kbd>
          </button>
          <Desk board={board} ready={initialized&&workersReady} folders={folders} workers={workers} sessions={summaries}
            project={(project,memory)=>requestReview({project,memory})} mission={selectWorker}
            session={key=>{const w=workspace.find(w=>w.session===key); if(w)open(w.path,key,w.name)}}
            folder={dir=>open(dir)}/>
          <Management onBoard={setBoard}
            request={reviewRequest}
            forgetMain={(project) => {
              const tab = tabs.find((t) => t.roomProject === project);
              if (tab) removeTab(tab);
              setWorkspace((prev) => prev.filter((w) => w.roomProject !== project));
            }}
            ready={initialized}
            settings={() => setAgentsOpen(true)}
            selectWorker={selectWorker}
            start={(view, profile) =>
              open(view.path, view.settings.session, basename(view.path) + " · Main", profile.provider, undefined, view.project)
            }
          />
          <button className="action primary" onClick={newSession}>
            <span>＋</span>New session
            <kbd>{provider === "codex" ? "Codex" : "Claude"}</kbd>
          </button>
          <button
            className="action"
            disabled={choosing}
            onClick={chooseProject}
          >
            <svg
              width="16"
              height="16"
              viewBox="0 0 20 20"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.6"
              aria-hidden="true"
            >
              <path d="M2 16V4h6l2 2h8v10z" />
            </svg>
            Open folder<kbd>⇧ Ctrl O</kbd>
          </button>
          <button
            aria-pressed={history}
            className="action"
            title="Ctrl + Shift + H"
            onClick={() => setHistory(!history)}
          >
            <svg
              width="16"
              height="16"
              viewBox="0 0 20 20"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.7"
              aria-hidden="true"
            >
              <circle cx="8" cy="8" r="5.5" />
              <path d="m12 12 5 5" />
            </svg>
            Search history<kbd>⇧ Ctrl H</kbd>
          </button>
          <div className="summary">
            <DailyCost limits={metrics[active]} />
            <button
              className="sessionCounts"
              onClick={showWorkspace}
              title="Manage sessions in Workspace"
            >
              <span>
                Open<b>{tabs.length}</b>
              </span>
              <span>
                Waiting<b className="Waiting">{waiting.length}</b>
              </span>
              <span>
                Detached<b>{known ? detached.length + detachedWorkers.length : "–"}</b>
              </span>
            </button>
          </div>
          <div className="tree">
            {attention.length > 0 && (
              <h3 title="Jump to the next one with Ctrl+Shift+J">
                Needs attention · ⇧ Ctrl J
              </h3>
            )}
            {waiting.map((w) => {
              const item = tracked.get(w.session)!;
              const secs = Math.max(0, Math.floor((clock - item.since) / 1000));
              return (
                <button
                  key={w.session}
                  className="attention"
                  onClick={() => open(w.path, w.session, w.name)}
                >
                  <small className={item.state}>
                    {item.state === "Permission" ? "Approval" : "Input"} ·{" "}
                    {secs < 60 ? secs + "s" : Math.floor(secs / 60) + "m"} ·{" "}
                    {basename(w.path)}
                  </small>
                  <span>{label(w)}</span>
                </button>
              );
            })}
            {finished.map((w) => (
              <button
                key={w.session}
                className="attention finished"
                onClick={() => open(w.path, w.session, w.name)}
              >
                <small className={tracked.get(w.session)?.state ?? "Completed"}>
                  {["Failed", "Error"].includes(tracked.get(w.session)?.state ?? "")
                    ? "Failed"
                    : "Finished"}{" "}
                  · {age(clock - unseen[w.session])} · {basename(w.path)}
                </small>
                <span>{label(w)}</span>
              </button>
            ))}
            {background.length > 0 && <h3>Background &amp; saved</h3>}
            {background.map((w) => (
              <div className="row" key={w.session}>
                <button
                  disabled={!known}
                  title={w.path}
                  onClick={() => open(w.path, w.session, w.name)}
                >
                  {!known
                    ? "Unavailable"
                    : live.includes(w.session)
                      ? "Reattach"
                      : !w.workerProject && w.provider === "codex"
                        ? "Pick thread"
                        : "Resume"}{" "}
                  · {label(w)}
                </button>
                {known && !live.includes(w.session) && (
                  <button
                    title="Forget shortcut"
                    onClick={() =>
                      setWorkspace(workspace.filter((v) => v !== w))
                    }
                  >
                    ×
                  </button>
                )}
              </div>
            ))}
            <h3>Projects</h3>
            {folders.length === 0 && <p>Opened folders appear here.</p>}
            {folders.map((folder) => (
              <div
                key={folder}
                className="project"
                {...drag("project", folder, (from) =>
                  setOrder(reorder(folders, from, folder)),
                )}
              >
                <div className="row">
                  <button
                    title={folder}
                    aria-expanded={!collapsed.includes(folder)}
                    onClick={() =>
                      setCollapsed((prev) =>
                        prev.includes(folder)
                          ? prev.filter((path) => path !== folder)
                          : [...prev, folder],
                      )
                    }
                  >
                    <span aria-hidden="true">
                      {collapsed.includes(folder) ? "▸" : "▾"}
                    </span>{" "}
                    {basename(folder)}
                  </button>
                  <button
                    className="pin"
                    title={
                      pinned.includes(folder) ? "Unpin project" : "Pin project"
                    }
                    aria-pressed={pinned.includes(folder)}
                    onClick={() =>
                      setPinned((prev) =>
                        prev.includes(folder)
                          ? prev.filter((p) => p !== folder)
                          : [folder, ...prev],
                      )
                    }
                  >
                    {pinned.includes(folder) ? "★" : "☆"}
                  </button>
                  <button
                    title="New session in this project"
                    aria-label={`New session in ${basename(folder)}`}
                    onClick={() => {
                      setCollapsed((prev) =>
                        prev.filter((path) => path !== folder),
                      );
                      open(folder);
                    }}
                  >
                    +
                  </button>
                  <button
                    title="Remove project from sidebar"
                    aria-label={`Remove ${basename(folder)} from sidebar`}
                    onClick={() => {
                      setRemovalError("");
                      setRemoving(folder);
                      removal.current?.showModal();
                    }}
                  >
                    ×
                  </button>
                </div>
                {!collapsed.includes(folder) && projectSessions(folder)}
              </div>
            ))}
          </div>
          <button
            className="action"
            onClick={() => setAgentsOpen(true)}
            title="Agent settings"
          >
            <span>⚙</span>Agents
          </button>
          <button className="action workspace" onClick={showWorkspace}>
            <span>▦</span>Workspace <kbd>{workspace.length + detachedWorkers.length}</kbd>
          </button>
        </div>
        <div className="work">
          <header>
            {" "}
            <button
              className="fold"
              aria-controls="sidebar"
              aria-expanded={!folded}
              title={
                folded
                  ? "Show sidebar (Ctrl+Shift+B)"
                  : "Hide sidebar (Ctrl+Shift+B)"
              }
              onClick={() => setFolded(!folded)}
            >
              <svg
                aria-hidden="true"
                width="19"
                height="18"
                viewBox="0 0 20 18"
                stroke="currentColor"
                fill="none"
                strokeWidth="1.5"
              >
                <rect x="1" y="1" width="18" height="16" rx="3" />
                <path d="M7 1v16" />
                <path d={folded ? "M11 6l3 3-3 3" : "M15 6l-3 3 3 3"} />
              </svg>
            </button>
            <nav aria-label="Open sessions">
              {visibleTabs.map((t) => (
                <div
                  style={{borderTop:styles[t.session]?.color && "3px solid "+styles[t.session].color}} className="tab" onContextMenu={event => contextMenu(event, t)}
                  key={t.id}
                  {...drag("tab", String(t.id), (from) => {
                    const source = tabs.find((x) => x.id === Number(from));
                    if (source) setTabs(reorder(tabs, source, t));
                  })}
                >
                  <button
                    aria-pressed={!history && !worker && active === t.id}
                    title={label(t) + " — " + t.path}
                    onClick={() => select(t)}
                  >
                    <span>
                      {styles[t.session]?.pin && "◆ "}{label(t)}
                      {!titles[t.session] &&
                      !isManual(t) &&
                      t.name === basename(t.path)
                        ? ` · ${t.id}`
                        : ""}
                    </span>
                    {badge(t)}
                  </button>
                  <button
                    className="hideTab"
                    title="Hide tab · stays connected in the sidebar"
                    aria-label={"Hide tab: " + label(t)}
                    onClick={() => hideTab(t)}
                  >
                    <svg
                      aria-hidden="true"
                      width="14"
                      height="14"
                      viewBox="0 0 16 16"
                      stroke="currentColor"
                      strokeWidth="1.8"
                      strokeLinecap="round"
                    >
                      <path d="M3 8h10" />
                    </svg>
                  </button>
                </div>
              ))}
              {missionTabs.map((item) => (
                <div className="tab workerTab" key={item.id} onContextMenu={event => contextMenu(event, item)}>
                  <button
                    aria-label={workerName(item) + " · " + item.state.replaceAll("_", " ")}
                    aria-pressed={!history && worker?.id === item.id}
                    title={workerName(item) + " — " + item.task}
                    onClick={() => selectWorker(item)}
                  >
                    <span>{workerName(item)}</span>
                    <small className="missionStatus" data-state={item.state} title={item.state.replaceAll("_", " ")}><i/><span>{item.state.replaceAll("_"," ")}</span></small>
                  </button>
                  <button className="hideTab hideMission" onClick={() => hideMission(item.id)}
                    aria-label={"Hide mission tab " + workerName(item)}
                    title="Hide tab · reopen from Missions">×</button>
                </div>
              ))}
            </nav>
            <button
              title="New session"
              aria-label="New session"
              onClick={newSession}
            >
              ＋
            </button>
            {current && !history && !worker && (
              <><Files key={current.id} root={current.worktree??current.path} source={{session:current.id}}/>
              <GitPanel reply={message=>draftFor(current.session,message)}
                key={current.worktree ?? current.path}
                path={current.worktree ?? current.path}
                openProject={(folder) =>
                  open(
                    folder,
                    undefined,
                    undefined,
                    current.provider ?? "claude",
                  )
                }
              /></>
            )}
            {folded && <button onClick={showWorkspace}>Workspace</button>}
            {current && !history && !worker && (
              <button
                title="Split terminal"
                aria-pressed={split}
                onClick={showSplit}
              >
                ◫ Split
              </button>
            )}
            <button
              title="Terminal preferences"
              aria-label="Terminal preferences"
              onClick={() => preferences.current?.showModal()}
            >
              Aa
            </button>
            {current && !history && !worker && (
              <button
                className="inspector"
                aria-expanded={details}
                onClick={() => setDetails(!details)}
                title="Session details"
              >
                <svg
                  width="16"
                  height="16"
                  viewBox="0 0 20 20"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.5"
                  aria-hidden="true"
                >
                  <rect x="1" y="2" width="18" height="16" rx="3" />
                  <path d="M13 2v16" />
                </svg>
                Details
              </button>
            )}
          </header>
          <div className="content">
            {history ? (
              <div className="history">
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    reload(refresh + 1);
                  }}
                >
                  <input
                    ref={input}
                    placeholder="Search Claude projects and conversations"
                    aria-label="Search history"
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                  />
                  <button>Refresh</button>
                  <button type="button" onClick={() => setHistory(false)}>
                    Back
                  </button>
                </form>
                <p role="status">
                  {busy
                    ? "Searching local conversations…"
                    : results.length === 0
                      ? query
                        ? "No matches. Try another title, path or message."
                        : "No saved conversations found."
                      : results.length === 1
                        ? "1 conversation"
                        : results.length + " conversations"}
                </p>
                {!busy &&
                  results.map((r) => (
                    <article key={r.id}>
                      <button
                        disabled={!r.available}
                        onClick={() => open(r.path, r.id, r.title)}
                      >
                        {!r.available
                          ? "Folder missing"
                          : tabs.some(
                                (t) =>
                                  t.session === r.id &&
                                  !["Ended", "Error"].includes(states[t.id]),
                              )
                            ? "Switch"
                            : live.includes(r.id)
                              ? "Reattach"
                              : "Resume"}
                      </button>
                      <h2 className="historyTitle">{r.title}</h2>
                      <p>
                        {new Date(r.updated * 1000).toLocaleString()} · {r.path}
                      </p>
                      <div>{r.preview}</div>
                    </article>
                  ))}
              </div>
            ) : worker ? (
              <WorkerPane key={worker.id} worker={worker} review={() => requestReview({ project: worker.project })}
                chat={(profile, worktree, draft) => {
                  if(draft)draftFor(worker.id,draft);
                  open(worker.path, worker.id, worker.role + " · Chat " + worker.id.slice(0, 6),
                  profile.provider, undefined, undefined, { project: worker.project, worktree });}} />
            ) : current ? (
              <aside
                hidden={!details}
                style={{ width: "min(" + prefs.right + "px, 34vw)" }}
              >
                {resizer("right")}
                <div className="row">
                  <h3>Session</h3>
                  <button
                    title="Hide session details"
                    onClick={() => setDetails(false)}
                  >
                    ×
                  </button>
                </div>
                <h2>{label(current)}</h2>
                <div className="agent">
                  <b>
                    {current.role && current.role + " · "}
                    {current.provider === "codex" ? "Codex CLI" : "Claude Code"}
                  </b>
                  {badge(current)}
                </div>
                {details && !current.workerProject && current.provider !== "codex" && (
                  <Metrics
                    key={current.id}
                    session={current.session}
                    line={metrics[current.id]}
                  />
                )}
                <h3>Project</h3>
                <strong>{basename(current.path)}</strong>
                <p>{current.path}</p>
                {current.worktree && <><h3>Mission workspace</h3><p>{current.worktree}</p></>}
                <h3>Session name</h3>
                <input
                  aria-label="Session name"
                  title="Type to override the tab title. Clear to restore it."
                  placeholder={label(current)}
                  value={isManual(current) ? current.name : ""}
                  onChange={(e) => {
                    const manual = !!e.target.value;
                    const name = e.target.value || basename(current.path);
                    setTabs(
                      tabs.map((t) =>
                        t.id === active ? { ...t, name, manual } : t,
                      ),
                    );
                    setWorkspace(
                      workspace.map((w) =>
                        w.session === current.session
                          ? { ...w, name, manual }
                          : w,
                      ),
                    );
                  }}
                />
                <p>
                  {current.provider === "codex"
                    ? "Local Codex session name"
                    : isManual(current)
                      ? "Clear to use Claude’s title."
                      : "Following Claude’s title"}
                </p>
                <h3>Actions</h3>
                <button
                  onClick={() =>
                    open(
                      current.path,
                      undefined,
                      undefined,
                      current.provider ?? "claude",
                    )
                  }
                >
                  ＋ New in this project
                </button>
                <button onClick={() => hideTab(current)}>Hide tab</button>
                {states[active] === "Ended" ? (
                  <button onClick={() => removeTab(current)}>Close tab</button>
                ) : (
                  <button onClick={() => requestEnd(current)}>
                    Close tab…
                  </button>
                )}
              </aside>
            ) : (
              <main>
                <div className="mark">❯_</div>
                <h1>{tabs.length ? "All session tabs hidden" : "Open a project"}</h1>
                {!!tabs.length && <button onClick={showWorkspace}>Show sessions</button>}
                <button onClick={chooseProject} disabled={choosing}>
                  Open folder…
                </button>{" "}
                <button onClick={() => setHistory(true)}>Search history</button>
                {detached.length > 0 && (
                  <p>
                    <button onClick={showWorkspace}>
                      View {detached.length} detached{" "}
                      {detached.length === 1 ? "session" : "sessions"}
                    </button>
                  </p>
                )}
                <p>
                  Claude and Codex sessions stay in tmux when the window closes.
                </p>
              </main>
            )}
            <div
              hidden={history || !current || !!worker}
              className={"panes " + (typeof shown==="string"?"":shown.axis)}
            >
              {tabs.map((t) => (
                <Pane
                  displayed={states[t.id]} draft={drafts[t.session]} setDraft={value=>setDrafts(prev=>({...prev,[t.session]:value}))}
                  prefs={prefs}
                  visible={
                    !history && !worker &&
                    panes.has(t.session)
                  }
                  activate={() => select(t)}
                  box={panes.get(t.session)}
                  key={t.id}
                  {...t}
                  active={!history && !worker && active === t.id}
                  onMetrics={(id, data) =>
                    setMetrics((prev) => ({ ...prev, [id]: data }))
                  }
                  update={update}
                />
              ))}
              {[...panes].map(([id,box])=>{
                if(owner(id)===id)return null;
                const tab=visibleTabs.find(t=>t.session===owner(id));
                if(!tab)return null;
                const root=tab.worktree??tab.path;
                const close=()=>removePane(id);
                return <div key={id} style={bounds(box)} className="toolPane">
                  {id.startsWith("files:")?
                    <Files source={{session:tab.id}} root={root} dock={{key:id,close}}/>:
                    <DockedDiff path={root} session={tab.session} close={close}
                      reply={message=>{draftFor(tab.session,message);select(tab)}}/>}
                </div>
              })}
              <PaneDividers bars={bars} adjust={(key,value)=>saveLayout(resize(tree,key,value))}/>
            </div>
          </div>
          <div
            className="dock"
            style={{ height: shellOpen ? shellHeight : undefined }}
            data-open={shellOpen}
          >
            {shellOpen && (
              <div
                className="splitter"
                role="separator"
                aria-label="Resize terminal"
                aria-orientation="horizontal"
                tabIndex={0}
                onKeyDown={(e) => {
                  if (["ArrowUp", "ArrowDown"].includes(e.key)) {
                    e.preventDefault();
                    setShellHeight((h) =>
                      Math.max(
                        145,
                        Math.min(
                          window.innerHeight * 0.7,
                          h + (e.key === "ArrowUp" ? 20 : -20),
                        ),
                      ),
                    );
                  }
                }}
                onPointerDown={(e) => {
                  e.preventDefault();
                  e.currentTarget.setPointerCapture(e.pointerId);
                }}
                onPointerMove={(e) => {
                  if (e.currentTarget.hasPointerCapture(e.pointerId))
                    setShellHeight(
                      Math.max(
                        145,
                        Math.min(
                          window.innerHeight * 0.7,
                          window.innerHeight - e.clientY,
                        ),
                      ),
                    );
                }}
              />
            )}
            <div className="dockbar">
              <button
                disabled={!current && !shell && !projects.length}
                aria-expanded={shellOpen}
                title="Toggle terminal (Ctrl + backtick)"
                onClick={toggleShell}
              >
                <span aria-hidden="true">❯_</span> Terminal{" "}
                {shellOpen ? "⌄" : "⌃"}
              </button>
              {shellOpen && shell ? (
                <>
                  <select
                    aria-label="Shell terminals"
                    title={shell.path}
                    value={shellId}
                    onChange={(e) => {
                      setShellId(Number(e.target.value));
                      setKillShell(false);
                    }}
                  >
                    {shells.map((s) => (
                      <option key={s.id} value={s.id}>
                        {s.name} · {s.id}
                      </option>
                    ))}
                  </select>
                  <span className="shellDir" title="Starting directory">
                    {shell.path}
                  </span>
                  {killShell ? (
                    <>
                      <button onClick={() => setKillShell(false)}>
                        Cancel
                      </button>
                      <button className="danger" onClick={endShell}>
                        End shell
                      </button>
                    </>
                  ) : (
                    <>
                      <button
                        title="New shell in active project"
                        onClick={() => addShell(current?.path ?? shell.path)}
                      >
                        ＋
                      </button>
                      <button
                        title="Terminate shell"
                        onClick={() => setKillShell(true)}
                      >
                        End…
                      </button>
                      <button title="Hide terminal" onClick={toggleShell}>
                        ×
                      </button>
                    </>
                  )}
                </>
              ) : (
                <kbd>Ctrl + &#96;</kbd>
              )}
            </div>
            {shells.map((s) => (
              <Pane
                key={s.id}
                prefs={prefs}
                {...s}
                active={shellOpen && s.id === shellId}
                onMetrics={() => {}}
                update={() => {}}
              />
            ))}
          </div>
        </div>
      </div>
    </>
  );
}

// xterm measures its grid once at open, so wait for the bundled faces.
Promise.allSettled([
  document.fonts.load('400 16px "JetBrains Mono"'),
  document.fonts.load('700 16px "JetBrains Mono"'),
]).then(() => {
  createRoot(document.getElementById("root")!).render(<App />);
});
