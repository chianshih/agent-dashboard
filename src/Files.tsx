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
import { FileSearch } from "./FileSearch";
import { FolderActions } from "./Desk";
import "./files.css";

export type Source = { session: number } | { project: number; mission: string };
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
  dock,
}: {
  source: Source;
  root: string;
  locked?: boolean;
  changed?: () => void;
  dock?: {key:string; close:()=>void};
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const [open, setOpen] = useState(!!dock);
  const [searching, search] = useState(false);
  const [line,setLine] = useState<number>();
  const [collapsed,collapse]=useState(false);
  const [storageError,warn]=useState("");
  const recoveryKey=dock?"dockFile:"+JSON.stringify([root,dock.key]):"";
  const Container = dock ? "div" : "dialog";
  const [dir, cd] = useState("");
  const [entries, list] = useState<Entry[]>([]);
  const [filter, filterBy] = useState("");
  const [doc, select] = useState<DocumentData>();
  const [text, edit] = useState("");
  const [mode, setMode] = useState<"preview" | "edit" | "both">("preview");
  const [error, fail] = useState("");
  const [busy, loading] = useState(false);
  const [revision, refresh] = useState(0);
  const [confirm, setConfirm] = useState<{ next?: string; line?: number }>();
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
  useEffect(()=>{
    if(!recoveryKey)return;
    try{
      const previous=JSON.parse(localStorage.getItem(recoveryKey)||"null");
      if(!previous?.path)return;
      const path:string=previous.path;
      cd(path.split("/").slice(0,-1).join("/"));
      if(typeof previous.edits==="string"&&typeof previous.original==="string"){
        select({path,text:previous.original});
        edit(previous.edits);
        setMode("edit");
      }else void load(path);
    }catch{warn("File recovery unavailable.")}
  },[recoveryKey]);
  useEffect(()=>{
    if(!recoveryKey||!doc)return;
    try{
      localStorage.setItem(recoveryKey,JSON.stringify(dirty?{path:doc.path,original:doc.text,edits:text}:{path:doc.path}));
      warn("");
    }catch{warn("Local storage full. Save edits before leaving this pane.")}
  },[doc,text,recoveryKey,dirty]);
  function move(path?: string, targetLine?:number) {
    if (busy) return;
    if (dirty) {
      setConfirm({ next: path,line:targetLine });
      return;
    }
    void load(path,targetLine);
  }
  async function load(path?: string,targetLine?:number) {
    setConfirm(undefined);
    if (!path) {
      if(dock){localStorage.removeItem(recoveryKey);dock.close();}
      else modal.current?.close();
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
      setLine(targetLine);
      if(targetLine)cd(path.split("/").slice(0,-1).join("/"));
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
      {!dock&&<button
        title="Workspace files"
        onClick={() => {
          setOpen(true);
          modal.current?.showModal();
        }}
      >
        Files
      </button>}
      <Container
        ref={(node:HTMLDivElement|HTMLDialogElement|null)=>{if(node instanceof HTMLDialogElement)modal.current=node}}
        aria-label="Workspace files"
        className={dock?"fileDesk embedded":"fileDesk"}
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
          {dock&&<button onClick={()=>collapse(!collapsed)} aria-pressed={!collapsed}>Browse</button>}
          <small title={root}>{root}</small>
          {!dock&&<FolderActions path={root} />}
          <button onClick={() => move()} disabled={busy}>
            Close
          </button>
        </div>
        {storageError&&<small role="alert">{storageError}</small>}
        {dock&&dirty&&<small>Unsaved draft stored locally until saved or discarded</small>}
        {error && <p role="alert">{error}</p>}
        {confirm && (
          <div className="fileBar" role="alert">
            <b>Discard unsaved edits?</b>
            <button onClick={() => setConfirm(undefined)}>Keep editing</button>
            <button onClick={() => load(confirm.next,confirm.line)}>Discard edits</button>
          </div>
        )}
        {open && (
          <div className={"fileGrid"+(collapsed?" solo":"")} inert={!!confirm}>
            <div className="fileListPane" hidden={collapsed}>
              <div className="fileBar">
                <button aria-pressed={!searching} onClick={()=>search(false)}>Folder</button>
                <button aria-pressed={searching} onClick={()=>search(true)}>Full text</button>
              </div>
              {searching?<FileSearch source={source} go={move}/>:<>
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
              </>}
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
                          onClick={() => {setLine(undefined);setMode("preview")}}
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
                            <Preview key={line} line={line}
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
      </Container>
    </>
  );
}
