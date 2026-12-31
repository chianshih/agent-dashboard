import { useEffect, useState } from "react";
import { room, type WorkerTab } from "./ProjectRoom";
type RecordRow = {
  id: number;
  title: string;
  body: string;
  kind: string;
  evidence: string;
  status: string;
  author: string;
  updated: number;
  verified_by: string;
  supersedes?: number;
  run: string;
};
type Page = { entries: RecordRow[]; warning: string };
export function MemoryPanel({
  project,
  path,
  selectWorker,
}: {
  project: number;
  path: string;
  selectWorker: (worker: WorkerTab) => void;
}) {
  const [query, search] = useState("");
  const [status, filter] = useState("");
  const [kind, group] = useState("");
  const [offset, page] = useState(0);
  const [result, setResult] = useState<Page>();
  const [revision, refresh] = useState(0);
  const [ids, check] = useState<number[]>([]);
  const [error, fail] = useState("");
  const [busy, wait] = useState(false);
  useEffect(() => {
    let live = true;
    check([]);
    setResult(undefined);
    const timer = setTimeout(
      () =>
        room<Page>(project, "memory_list", {
          query: query.trim(),
          status,
          kind,
          offset,
        }).then(
          (p) => {
            if (live) {
              setResult(p);
              fail("");
            }
          },
          (e) => {
            if (live) fail(String(e));
          },
        ),
      160,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [project, revision, query, kind, status, offset]);
  async function act(action: string, selected = ids) {
    wait(true);
    try {
      await room(project, action, { ids: selected });
      refresh((n) => n + 1);
    } catch (e) {
      fail(String(e));
    } finally {
      wait(false);
    }
  }
  const rows = result?.entries.slice(0, 30) ?? [];
  const pending = rows.filter((r) => r.status === "proposed").map((r) => r.id);
  return (
    <div className="memoryPanel">
      <h3>Project memory</h3>
      <div className="fileBar">
        <input
          type="search"
          aria-label="Search memory"
          placeholder="Search title, text and evidence"
          value={query}
          onChange={(e) => {
            page(0);
            search(e.target.value);
          }}
        />
        <select
          aria-label="Memory status"
          value={status}
          onChange={(e) => {
            page(0);
            filter(e.target.value);
          }}
        >
          <option value="">Active</option>
          {["proposed", "verified", "rejected", "superseded"].map((s) => (
            <option key={s}>{s}</option>
          ))}
        </select>
        <select
          aria-label="Memory kind"
          value={kind}
          onChange={(e) => {
            page(0);
            group(e.target.value);
          }}
        >
          <option value="">All kinds</option>
          {["finding", "decision", "verification", "progress"].map((s) => (
            <option key={s}>{s}</option>
          ))}
        </select>
        <button onClick={() => refresh((n) => n + 1)}>Refresh</button>
      </div>
      {error && <p role="alert">{error}</p>}
      {result?.warning && (
        <p role="alert">
          {result.warning}{" "}
          <button onClick={() => act("memory_sync")}>Retry export</button>
        </p>
      )}
      {!!pending.length && (
        <div className="fileBar">
          <button
            onClick={() => check(ids.length === pending.length ? [] : pending)}
          >
            {ids.length === pending.length
              ? "Clear selection"
              : "Select proposed"}
          </button>
          <button disabled={busy || !ids.length} onClick={() => act("verify")}>
            Verify ({ids.length})
          </button>
          <button
            disabled={busy || !ids.length}
            onClick={() => act("reject_memory")}
          >
            Reject ({ids.length})
          </button>
        </div>
      )}
      {rows.map((r) => (
        <article key={r.id}>
          <label>
            {r.status === "proposed" && (
              <input
                type="checkbox"
                checked={ids.includes(r.id)}
                onChange={(e) =>
                  check(
                    e.target.checked
                      ? [...ids, r.id]
                      : ids.filter((id) => id !== r.id),
                  )
                }
              />
            )}{" "}
            #{r.id} · {r.title}
          </label>
          <small>
            {r.kind} · {r.author} · {r.status}{" "}
            {r.verified_by && "· verified by " + r.verified_by}{" "}
            {r.supersedes && "· replacement for #" + r.supersedes} ·{" "}
            {new Date(r.updated * 1000).toLocaleString()}
          </small>
          <details>
            <summary>Content and evidence</summary>
            <pre>{r.body}</pre>
            <pre>{r.evidence}</pre>
            <div className="fileBar">
              {/^[0-9a-f-]{36}$/.test(r.run) &&
                !r.author.startsWith("main:") &&
                r.author !== "human" && (
                  <button
                    onClick={() =>
                      room<WorkerTab>(project, "job", { id: r.run }).then(
                        (w) => selectWorker({ ...w, project, path }),
                        () => fail("Source mission unavailable"),
                      )
                    }
                  >
                    Source mission
                  </button>
                )}
              {["proposed", "verified"].includes(r.status) && (
                <button disabled={busy} onClick={() => act("retire", [r.id])}>
                  Retire
                </button>
              )}
            </div>
          </details>
        </article>
      ))}
      {result && !rows.length && <p>No matching records.</p>}
      <div className="fileBar">
        {offset > 0 && (
          <button onClick={() => page(offset - 30)}>Previous</button>
        )}
        {(result?.entries.length ?? 0) > 30 && (
          <button onClick={() => page(offset + 30)}>Next</button>
        )}
      </div>
    </div>
  );
}
