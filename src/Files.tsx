import {
  useEffect,
  useRef,
  useState,
  lazy,
  Suspense,
  Component,
  type ReactNode,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { FolderActions } from "./Desk";
import "./files.css";

type Source = { session: number } | { project: number; mission: string };
type Entry = { name: string; dir: boolean };
type DocumentData = { path: string; text: string; bytes?: ArrayBuffer };
const Preview = lazy(() => import("./Preview"));
class PreviewBoundary extends Component<
  { children: ReactNode },
  { failed: boolean }
> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return this.state.failed ? (
      <p role="alert">Preview unavailable. Try opening the source.</p>
    ) : (
      this.props.children
    );
  }
}
export function Files({
  source,
  root,
  locked = false,
  changed,
}: {
  source: Source;
  root: string;
  locked?: boolean;
  changed?: () => void;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const [open, setOpen] = useState(false);
  const [dir, cd] = useState("");
  const [entries, list] = useState<Entry[]>([]);
  const [filter, filterBy] = useState("");
  const [doc, select] = useState<DocumentData>();
  const [text, edit] = useState("");
  const [mode, setMode] = useState<"preview" | "edit" | "both">("preview");
  const [error, fail] = useState("");
  const [busy, loading] = useState(false);
  const [revision, refresh] = useState(0);
  const [confirm, setConfirm] = useState<{ next?: string }>();
  const key = JSON.stringify(source);
  const dirty = !!doc && doc.text !== text;
  const markdown = doc && /\.(md|mdx|markdown|mmd|mermaid)$/i.test(doc.path);
  useEffect(() => {
    if (!open) return;
    let live = true;
    list([]);
    filterBy("");
    fail("");
    invoke<Entry[]>("files_list", { source, path: dir })
      .then((items) => {
        if (live) list(items);
      })
      .catch((e) => {
        if (live) fail(String(e));
      });
    return () => {
      live = false;
    };
  }, [open, dir, key, revision]);
  function move(path?: string) {
    if (busy) return;
    if (dirty) {
      setConfirm({ next: path });
      return;
    }
    void load(path);
  }
  async function load(path?: string) {
    setConfirm(undefined);
    if (!path) {
      modal.current?.close();
      return;
    }
    loading(true);
    fail("");
    try {
      const data = await invoke<ArrayBuffer>("files_read", { source, path });
      const bytes = /\.(png|webp|gif|jpe?g|avif|pdf)$/i.test(path)
        ? data
        : undefined;
      const value = bytes
        ? ""
        : new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
            data,
          );
      if (value.includes("\0")) throw Error("Binary file");
      select({ path, text: value, bytes });
      edit(value);
      setMode("preview");
    } catch (e) {
      fail(
        e instanceof TypeError
          ? "Only UTF-8 text and supported media can be previewed."
          : String(e),
      );
    } finally {
      loading(false);
    }
  }
  async function save() {
    if (!doc || doc.bytes || !dirty || busy || locked || confirm) return;
    loading(true);
    fail("");
    try {
      await invoke("files_save", {
        source,
        path: doc.path,
        original: doc.text,
        text,
      });
      select({ ...doc, text });
      changed?.();
    } catch (e) {
      fail(String(e));
    } finally {
      loading(false);
    }
  }
  return (
    <>
      <button
        title="Workspace files"
        onClick={() => {
          setOpen(true);
          modal.current?.showModal();
        }}
      >
        Files
      </button>
      <dialog
        ref={modal}
        aria-label="Workspace files"
        className="fileDesk"
        onCancel={(e) => {
          e.preventDefault();
          if (confirm) setConfirm(undefined);
          else move();
        }}
        onClose={() => {
          setOpen(false);
          select(undefined);
          edit("");
          setConfirm(undefined);
        }}
        onKeyDown={(e) => {
          if (e.ctrlKey && e.code === "KeyS") {
            e.preventDefault();
            void save();
          }
        }}
      >
        <div className="fileBar">
          <b>Files</b>
          <small title={root}>{root}</small>
          <FolderActions path={root} />
          <button onClick={() => move()} disabled={busy}>
            Close
          </button>
        </div>
        {error && <p role="alert">{error}</p>}
        {confirm && (
          <div className="fileBar" role="alert">
            <b>Discard unsaved edits?</b>
            <button onClick={() => setConfirm(undefined)}>Keep editing</button>
            <button onClick={() => load(confirm.next)}>Discard edits</button>
          </div>
        )}
        {open && (
          <div className="fileGrid" inert={!!confirm}>
            <div className="fileListPane">
              <div className="fileBar">
                <button
                  disabled={!dir}
                  onClick={() => cd(dir.split("/").slice(0, -1).join("/"))}
                >
                  ↑ Up
                </button>
                <button onClick={() => refresh((n) => n + 1)}>Refresh</button>
              </div>
              <small>/{dir}</small>
              <input
                type="search"
                aria-label="Filter files"
                placeholder="Filter this folder"
                value={filter}
                onChange={(e) => filterBy(e.target.value)}
              />
              <div>
                {entries
                  .filter((e) =>
                    e.name.toLowerCase().includes(filter.toLowerCase()),
                  )
                  .map((item) => {
                    const path = dir ? dir + "/" + item.name : item.name;
                    return (
                      <button
                        key={path}
                        disabled={busy}
                        title={item.name}
                        aria-pressed={path === doc?.path}
                        onClick={() => (item.dir ? cd(path) : move(path))}
                      >
                        <span>{item.dir ? "▸" : "·"}</span> {item.name}
                      </button>
                    );
                  })}
              </div>
            </div>
            <div className="fileContent">
              {doc ? (
                <>
                  <div className="fileBar">
                    <small title={doc.path}>
                      {dirty ? "● " : ""}
                      {doc.path}
                    </small>
                    <button disabled={busy} onClick={() => move(doc.path)}>
                      Reload
                    </button>
                    {!doc.bytes && (
                      <>
                        <button
                          aria-pressed={mode === "preview"}
                          onClick={() => setMode("preview")}
                        >
                          Preview
                        </button>
                        {!locked && (
                          <>
                            <button
                              aria-pressed={mode === "edit"}
                              onClick={() => setMode("edit")}
                            >
                              Edit
                            </button>
                            {markdown && (
                              <button
                                aria-pressed={mode === "both"}
                                onClick={() => setMode("both")}
                              >
                                Live
                              </button>
                            )}
                            <button
                              className="primary"
                              disabled={!dirty || busy}
                              onClick={save}
                            >
                              Save
                            </button>
                          </>
                        )}
                      </>
                    )}
                  </div>
                  <div className="fileViews">
                    {mode !== "preview" && !locked && (
                      <textarea
                        spellCheck={false}
                        aria-label="File editor"
                        value={text}
                        disabled={busy}
                        onChange={(e) => {
                          const input = e.target.value;
                          edit(
                            doc.text.includes("\r\n") &&
                              !/(?<!\r)\n/.test(doc.text)
                              ? input.replaceAll("\n", "\r\n")
                              : input,
                          );
                        }}
                      />
                    )}
                    {(mode !== "edit" || locked) && (
                      <div className="filePreview" key={doc.path}>
                        <PreviewBoundary>
                          <Suspense fallback={<p>Loading preview…</p>}>
                            <Preview
                              path={doc.path}
                              bytes={doc.bytes}
                              text={text}
                            />
                          </Suspense>
                        </PreviewBoundary>
                      </div>
                    )}
                  </div>
                </>
              ) : (
                <p>{busy ? "Loading…" : "Select a file to preview it."}</p>
              )}
              {locked && <small>Read only until Main review finishes.</small>}
            </div>
          </div>
        )}
      </dialog>
    </>
  );
}
