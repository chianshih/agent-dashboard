import { load, type Profile } from "./Agents";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

type Counts = [number, number] | null;
export type Repo = {
  root: string;
  branch: string;
  tracking: string;
  branches: string[];
  files: {
    index: string;
    work: string;
    file: string;
    staged: Counts;
    unstaged: Counts;
    size: number | null;
  }[];
  trees: { path: string; branch: string }[];
  commits: { hash: string; author: string; when: string; subject: string }[];
};
type Item = {
  file: string;
  staged: boolean;
  code: string;
  counts: Counts;
  size?: number | null;
};
const LARGE = 10_000_000;
const SHOWN = 200;
const separateRepo = (i: Item) => i.file.endsWith("/");
function concern(i: Item) {
  // Files already in history are not new exposure.
  if (i.code !== "?" && i.code !== "A") return "";
  const name = i.file.split("/").pop() ?? "";
  if (
    /(^|[._-])(secrets?|credentials?|private|tokens?|passwords?)([._-]|$)/i.test(
      name,
    ) ||
    /^\.env(\.|$)|^id_(rsa|ed25519|ecdsa)$|\.(pem|key|p12|pfx|keystore)$/i.test(
      name,
    )
  )
    return "may be private";
  if ((i.size ?? 0) > LARGE) return Math.round(i.size! / 1e6) + " MB";
  return "";
}
type Selection = { file: string; staged: boolean } | { hash: string };
type View = "changes" | "history" | "branches";
const labels: Record<string, string> = {
  M: "Modified",
  A: "Added",
  D: "Deleted",
  T: "Type changed",
  "?": "Untracked",
  U: "Conflict",
};
const conflict = (index: string, work: string) =>
  index === "U" || work === "U" || ["AA", "DD"].includes(index + work);

function Patch({ text }: { text: string }) {
  let before = 0,
    after = 0,
    inside = false;
  return (
    <pre>
      {text.split("\n").map((line, i) => {
        let kind = "",
          left = "",
          right = "";
        const hunk = line.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)/);
        if (hunk) {
          before = Number(hunk[1]);
          after = Number(hunk[2]);
          inside = true;
          kind = "hunk";
        } else if (line.startsWith("diff --git ")) {
          inside = false;
          kind = "fileHead";
        } else if (inside && line.startsWith("+")) {
          kind = "added";
          right = String(after++);
        } else if (inside && line.startsWith("-")) {
          kind = "removed";
          left = String(before++);
        } else if (inside && line.startsWith(" ")) {
          left = String(before++);
          right = String(after++);
        } else kind = "meta";
        return (
          <span key={i} className={kind} data-old={left} data-new={right}>
            {line + "\n"}
          </span>
        );
      })}
    </pre>
  );
}

export function GitPanel({
  path,
  openProject,
}: {
  path: string;
  openProject: (folder: string) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [visible, setVisible] = useState(false);
  const [repo, setRepo] = useState<Repo | null>();
  const [error, setError] = useState("");
  const [actionError, setActionError] = useState("");
  const [revision, refresh] = useState(0);
  const [selection, choose] = useState<Selection>();
  const [diff, setDiff] = useState("");
  const [branch, setBranch] = useState("");
  const [create, setCreate] = useState(false);
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState("");
  const [view, setView] = useState<View>("changes");
  const messageBox = useRef<HTMLTextAreaElement>(null);
  const [message, setMessage] = useState("");
  const focusDraft = useRef(false);
  useEffect(() => {
    if (!pending && focusDraft.current) {
      focusDraft.current = false;
      messageBox.current?.focus();
    }
  }, [pending, message]);
  const [provider, setProvider] = useState<Profile["provider"]>(() => {
    const saved = localStorage.getItem("gitCommitProvider");
    return saved === "claude" || saved === "codex" ? saved : load().main.provider;
  });
  const confirmDraft = useRef<HTMLDialogElement>(null);
  const [filter, setFilter] = useState("");
  const [all, setAll] = useState(false);
  const [confirm, setConfirm] = useState<Item[]>();
  const [task, setTask] = useState("");
  const [reading, setReading] = useState(false);
  useEffect(() => {
    function reset() {
      setRepo(undefined);
      choose(undefined);
      setConfirm(undefined);
      setMessage("");
      setNotice("");
      setActionError("");
      setBranch("");
      refresh((n) => n + 1);
    }
    window.addEventListener("dashboard-workspace", reset);
    return () => window.removeEventListener("dashboard-workspace", reset);
  }, []);
  useEffect(() => {
    let disposed = false,
      timer = 0;
    async function read() {
      setReading(true);
      try {
        const next = await invoke<Repo | null>("git_status", { path });
        if (!disposed) {
          setRepo(next);
          setError("");
        }
      } catch (e) {
        if (!disposed) { setRepo(undefined); setError(String(e)); }
      } finally {
        if (!disposed) {
          setReading(false);
          timer = window.setTimeout(read, visible ? 10000 : 30000);
        }
      }
    }
    read();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [path, revision, visible]);
  useEffect(() => {
    if (!selection || !visible || !repo) return;
    let disposed = false;
    invoke<string>("hash" in selection ? "git_show" : "git_diff", {
      path: repo.root,
      ...selection,
    })
      .then((text) => {
        if (!disposed) setDiff(text || "No changes in this view.");
      })
      .catch((e) => {
        if (!disposed) setDiff(String(e));
      });
    return () => {
      disposed = true;
    };
  }, [path, selection, repo, visible]);
  function select(next?: Selection) {
    setDiff("Loading diff…");
    choose(next);
  }
  function show(next: View) {
    setView(next);
    setConfirm(undefined);
    select();
    setActionError("");
    setNotice("");
  }
  async function run(label: string, action: () => Promise<string>) {
    if (pending) return;
    setPending(true);
    setTask(label);
    setConfirm(undefined);
    setActionError("");
    setNotice("");
    try {
      setNotice(await action());
    } catch (e) {
      setActionError(String(e));
    } finally {
      setPending(false);
      refresh((n) => n + 1);
    }
  }
  const apply = () =>
    run(create ? "Creating worktree" : "Switching branch", async () => {
      const folder = await invoke<string>("git_branch", {
        path: repo?.root,
        branch,
        create,
      });
      select();
      setBranch("");
      return create ? "Created " + folder : "Switched to " + branch;
    });
  const stage = (items: Item[], add: boolean) =>
    run((add ? "Staging " : "Unstaging ") + count(items.length), async () => {
      const files = items.map((i) => i.file);
      await invoke("git_stage", { path: repo?.root, files, add });
      if (selection && "file" in selection && files.includes(selection.file))
        select({ file: selection.file, staged: add });
      return "";
    });
  const commit = () =>
    run("Committing", async () => {
      const hash = await invoke<string>("git_commit", {
        path: repo?.root,
        message,
        expected: staged.map((i) => i.file),
      });
      setMessage("");
      select();
      return "Committed " + hash + " to " + repo?.branch;
    });
  const count = (n: number) =>
    n.toLocaleString() + (n === 1 ? " file" : " files");
  const staged: Item[] = [],
    working: Item[] = [],
    conflicts: Item[] = [];
  for (const f of repo?.files ?? []) {
    const { file, index, work } = f;
    if (conflict(index, work)) {
      conflicts.push({ file, staged: false, code: "U", counts: null });
      continue;
    }
    if (index !== " " && index !== "?")
      staged.push({ file, staged: true, code: index, counts: f.staged, size: f.size });
    if (work !== " ")
      working.push({ file, staged: false, code: work, counts: f.unstaged, size: f.size });
  }
  const draftRisk = staged.find(item => concern({...item, code: "A"}));
  const providerName = provider === "claude" ? "Claude" : "Codex";
  const draftDisabled = pending || !staged.length || !!conflicts.length || !!message.trim();
  function generateMessage() {
    if (!repo || draftDisabled) return;
    confirmDraft.current?.close();
    return run(`Drafting a commit message with ${providerName}`, async () => {
      const draft = await invoke<string>("git_generate_message", {
        path: repo.root,
        request: {
          provider,
          branch: repo.branch,
          head: repo.commits[0]?.hash ?? "",
          expected: staged.map(item => item.file),
        },
      });
      focusDraft.current = true;
      setMessage(draft);
      return "";
    });
  }
  const target = repo?.root + "-" + branch.replaceAll("/", "-");
  function group(title: string, items: Item[], add?: boolean) {
    if (!items.length) return null;
    const needle = filter.trim().toLowerCase();
    const matches = needle
      ? items.filter((i) => i.file.toLowerCase().includes(needle))
      : items;
    const shown = all ? matches : matches.slice(0, SHOWN);
    const eligible = matches.filter((i) => !separateRepo(i));
    const what = needle ? count(eligible.length) : "all";
    return (
      <>
        <div className="groupHead">
          <h3>
            {title} · {matches.length.toLocaleString()}
          </h3>
          {add !== undefined && (
            <button
              disabled={pending || !eligible.length}
              onClick={() => {
                if (add && (eligible.length > 50 || eligible.some(concern)))
                  setConfirm(eligible);
                else stage(eligible, add);
              }}
            >
              {(add ? "Stage " : "Unstage ") + what}
            </button>
          )}
        </div>
        {shown.map((item) => {
          const slash = item.file.replace(/\/$/, "").lastIndexOf("/") + 1;
          return (
            <div className="fileRow" key={item.file}>
              <button
                className="fileName"
                title={(labels[item.code] ?? item.code) + " · " + item.file}
                aria-pressed={
                  !!selection &&
                  "file" in selection &&
                  item.file === selection.file &&
                  item.staged === selection.staged
                }
                onClick={() => select({ file: item.file, staged: item.staged })}
              >
                <b className={"code code" + item.code}>
                  {item.code === "?" ? "N" : item.code}
                </b>
                <span>
                  {item.file.slice(slash)}
                  <small>{item.file.slice(0, slash)}</small>
                </span>
                {concern(item) && (
                  <small className="Waiting">{concern(item)}</small>
                )}
                {item.counts && (
                  <small className="counts">
                    <ins>+{item.counts[0]}</ins>{" "}
                    <del>−{item.counts[1]}</del>
                  </small>
                )}
              </button>
              {add !== undefined && !separateRepo(item) && (
                <button
                  className="stageButton"
                  disabled={pending}
                  title={add ? "Stage file" : "Unstage file"}
                  aria-label={(add ? "Stage " : "Unstage ") + item.file}
                  onClick={() => stage([item], add)}
                >
                  {add ? "＋" : "−"}
                </button>
              )}
            </div>
          );
        })}
        {shown.length < matches.length && (
          <button onClick={() => setAll(true)}>
            Show {(matches.length - shown.length).toLocaleString()} more
          </button>
        )}
      </>
    );
  }
  return (
    <>
      <button
        title={
          repo
            ? repo.branch + " · " + repo.files.length + " changed files"
            : "Git"
        }
        className="gitButton"
        onClick={() => {
          setVisible(true);
          dialog.current?.showModal();
        }}
      >
        <svg
          width="15"
          height="16"
          viewBox="0 0 16 18"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.6"
          aria-hidden="true"
        >
          <circle cx="4" cy="3" r="2" />
          <circle cx="12" cy="5" r="2" />
          <circle cx="4" cy="15" r="2" />
          <path d="M4 5v8m8-6c0 5-8 2-8 6" />
        </svg>
        <span>{repo?.branch || "Git"}</span>
        {!!repo?.files.length && <b>{repo.files.length}</b>}
      </button>
      <dialog
        className="gitPanel"
        ref={dialog}
        aria-labelledby="gitTitle"
        onClose={() => {
          setVisible(false);
          setConfirm(undefined);
          setFilter("");
          setAll(false);
          select();
          setBranch("");
        }}
      >
        <div className="row">
          <h2 id="gitTitle">Git · {repo?.branch || "Project"}</h2>
          <button onClick={() => refresh((n) => n + 1)}>
            {reading ? "Refreshing…" : "Refresh"}
          </button>
          <button onClick={() => dialog.current?.close()}>
            Done
          </button>
        </div>
        <p>
          {repo?.root || path} {repo?.tracking && " · " + repo.tracking}
        </p>
        {notice && <p role="status">{notice}</p>}
        {actionError && <p role="alert">{actionError}</p>}
        {pending && (
          <p role="status" className="Working">
            {task}… You can close this panel. It continues in the background.
          </p>
        )}
        {error ? (
          <p role="alert">{error}</p>
        ) : repo === undefined ? (
          <p>Reading Git status…</p>
        ) : !repo ? (
          <p>
            No Git repository selected. In a managed project, choose Projects &amp; decisions → Workspace to select a repository.
          </p>
        ) : (
          <>
            <div className="ranges gitViews" aria-label="Git views">
              {(["changes", "history", "branches"] as const).map((v) => (
                <button
                  key={v}
                  aria-pressed={view === v}
                  onClick={() => show(v)}
                >
                  {v === "changes"
                    ? "Changes · " + repo.files.length
                    : v === "history"
                      ? "History"
                      : "Branches & worktrees"}
                </button>
              ))}
            </div>
            {confirm && (
              <div className="stageConfirm" role="alertdialog" aria-label="Confirm staging">
                <p>
                  <b>Stage {count(confirm.length)}?</b>{" "}
                  {confirm.some(concern)
                    ? "Check these first. Private files are matched by name only, so others may be missed."
                    : "Review the list if you did not expect this many."}
                </p>
                {confirm.some(concern) && (
                  <ul>
                    {confirm.filter(concern).map((i) => (
                      <li key={i.file}>
                        {i.file} <small>{concern(i)}</small>
                      </li>
                    ))}
                  </ul>
                )}
                <div className="row">
                  <button onClick={() => setConfirm(undefined)}>Cancel</button>
                  {confirm.some(concern) && (
                    <button
                      disabled={!confirm.some((i) => !concern(i))}
                      onClick={() => stage(confirm.filter((i) => !concern(i)), true)}
                    >
                      Stage {count(confirm.filter((i) => !concern(i)).length)},
                      skip these
                    </button>
                  )}
                  <button onClick={() => stage(confirm, true)}>
                    Stage everything
                  </button>
                </div>
              </div>
            )}
            {view === "changes" && repo.files.length > 20 && (
              <input
                aria-label="Filter changed files"
                placeholder="Filter files by name or folder"
                value={filter}
                onChange={(e) => {
                  setFilter(e.target.value);
                  setConfirm(undefined);
                }}
              />
            )}
            {view !== "branches" && (
              <div className="gitReview">
                <div className="fileList">
                  {view === "changes" ? (
                    <>
                      {!repo.files.length && <p>Clean working tree</p>}
                      {group("Conflicts", conflicts)}
                      {group("Staged", staged, false)}
                      {group("Changes", working, true)}
                    </>
                  ) : (
                    <>
                      {!repo.commits.length && <p>No commits yet</p>}
                      {repo.commits.map((c) => (
                        <button
                          key={c.hash}
                          className="commitRow"
                          aria-pressed={
                            !!selection &&
                            "hash" in selection &&
                            selection.hash === c.hash
                          }
                          onClick={() => select({ hash: c.hash })}
                        >
                          <span>{c.subject}</span>
                          <small>
                            {c.hash} · {c.author} · {c.when}
                          </small>
                        </button>
                      ))}
                    </>
                  )}
                </div>
                <div className="patch">
                  {selection ? (
                    <>
                      <strong>
                        {"hash" in selection
                          ? "Commit " + selection.hash
                          : selection.file +
                            (selection.staged ? " · Staged" : " · Not staged")}
                      </strong>
                      <Patch text={diff} />
                    </>
                  ) : (
                    <p>
                      Select a {view === "changes" ? "file" : "commit"} to
                      preview its changes.
                    </p>
                  )}
                </div>
              </div>
            )}
            {view === "changes" && !confirm && staged.some(concern) && (
              <div className="stageConfirm" role="alert">
                <span>
                  {count(staged.filter(concern).length)} staged for this commit
                  may be private or very large, such as{" "}
                  <b>{staged.find(concern)!.file}</b>.
                </span>{" "}
                <button
                  disabled={pending}
                  onClick={() => stage(staged.filter(concern), false)}
                >
                  Unstage these
                </button>
              </div>
            )}
            {view === "changes" && !!repo.files.length && (
              <>
                <form
                  className="commitBox"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void commit();
                  }}
                >
                  <textarea
                    ref={messageBox}
                    aria-label="Commit message"
                    rows={2}
                    placeholder={
                      staged.length
                        ? "Commit message"
                        : "Stage files to write a commit"
                    }
                    disabled={pending || !staged.length}
                    value={message}
                    onChange={(e) => setMessage(e.target.value)}
                  />
                  <button
                    className="primary"
                    disabled={
                      pending ||
                      !staged.length ||
                      !!conflicts.length ||
                      !message.trim()
                    }
                  >
                    {pending
                      ? "Working…"
                      : "Commit " +
                        staged.length +
                        (staged.length === 1 ? " file" : " files")}
                  </button>
                </form>
                <div className="commitDraft">
                  <small id="commitDraftHint">
                    {message.trim() ? "Edit the message above, then click Commit when ready." :
                      !staged.length ? "Stage files to generate a commit message." :
                      conflicts.length ? "Resolve conflicts before committing." :
                      `Sends a staged diff preview to ${providerName} to draft an editable message.`}
                  </small>
                  <select aria-label="Commit message provider" value={provider} disabled={pending}
                    onChange={e => {
                      const choice = e.target.value === "claude" ? "claude" : "codex";
                      setProvider(choice);
                      localStorage.setItem("gitCommitProvider", choice);
                    }}>
                    <option value="codex">Codex · Luna</option>
                    <option value="claude">Claude · Haiku</option>
                  </select>
                  <button type="button" className="primary" disabled={draftDisabled || !!confirm}
                    aria-describedby="commitDraftHint" onClick={() => {
                      if (draftRisk || staged.length > 50) confirmDraft.current?.showModal();
                      else void generateMessage();
                    }}>Generate message</button>
                </div>
                <dialog ref={confirmDraft} aria-label="Review staged diff sharing" className="draftConfirm">
                  <h2>Generate a message for {count(staged.length)}?</h2>
                  {draftRisk && <p role="alert">{draftRisk.file} may be private or very large.</p>}
                  <p>{providerName} will receive a preview of the staged diff, including files hidden by the filter. You can edit the message before committing.</p>
                  <div className="row">
                    <button onClick={() => confirmDraft.current?.close()}>Cancel</button>
                    <button disabled={draftDisabled} onClick={generateMessage}>Generate message</button>
                  </div>
                </dialog>
              </>
            )}
            {view === "branches" && (
              <>
            <h3>Worktrees</h3>
            {repo.trees.map((tree) => (
              <div className="treeLine" key={tree.path}>
                <b>{tree.branch}</b>
                <span>{tree.path}</span>
                {tree.path === repo.root ? (
                  <small>Current</small>
                ) : (
                  <button
                    disabled={pending}
                    onClick={() => {
                      dialog.current?.close();
                      openProject(tree.path);
                    }}
                  >
                    Open session
                  </button>
                )}
              </div>
            ))}
            <div className="ranges branchMode">
              <button
                disabled={pending}
                aria-pressed={!create}
                onClick={() => {
                  setCreate(false);
                  setBranch("");
                  setActionError("");
                }}
              >
                Switch branch
              </button>
              <button
                disabled={pending}
                aria-pressed={create}
                onClick={() => {
                  setCreate(true);
                  setBranch("");
                  setActionError("");
                }}
              >
                New worktree
              </button>
            </div>
            {create ? (
              <input
                disabled={pending}
                aria-label="New branch name"
                placeholder="feature/my-task"
                value={branch}
                onChange={(e) => setBranch(e.target.value)}
              />
            ) : (
              <select
                disabled={pending}
                aria-label="Local branch"
                value={branch}
                onChange={(e) => setBranch(e.target.value)}
              >
                <option value="">Select a local branch</option>
                {repo.branches
                  .filter((b) => b !== repo.branch)
                  .map((b) => (
                    <option key={b}>{b}</option>
                  ))}
              </select>
            )}
            <p>
              {create
                ? "Creates a new branch from HEAD without uncommitted changes" +
                  (branch ? " in " + target : ".")
                : repo.files.length
                  ? "Commit or stash changes before switching. You can still create a worktree."
                  : "Switching updates files for every session in this working tree."}
            </p>
            <button
              className="primary"
              disabled={pending || !branch || (!create && !!repo.files.length)}
              onClick={apply}
            >
              {pending
                ? "Working…"
                : create
                  ? "Create worktree"
                  : "Switch to " + (branch || "branch")}
            </button>
              </>
            )}
          </>
        )}
      </dialog>
    </>
  );
}
