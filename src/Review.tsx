import { useMemo, useState, useEffect } from "react";
import { parsePatch, type Line } from "./patch";
function reference(line: Line) {
  return (
    line.file +
    " · " +
    (line.next !== undefined ? "new " + line.next : "old " + line.old)
  );
}
export function Review({
  text,
  file,
  reply,
  draftKey,
}: {
  text: string;
  file: string;
  draftKey?: string;
  reply?: (message: string) => void;
}) {
  const { lines, rows } = useMemo(() => parsePatch(text, file), [text, file]);
  const [split, toggle] = useState(false);
  const [initial]=useState<{selected?:Line;note?:string}>(()=>{try{return JSON.parse(localStorage.getItem(draftKey??"")||"{}")}catch{return {}}});
  const [selected, pick] = useState<Line|undefined>(initial.selected);
  const [note, write] = useState(initial.note??"");
  const [status, report] = useState("");
  useEffect(()=>{
    if(!draftKey)return;
    try{
      if(selected&&note)localStorage.setItem(draftKey,JSON.stringify({selected,note}));
      else localStorage.removeItem(draftKey);
    }catch{report("Local draft storage unavailable. Copy before leaving.")}
  },[draftKey,selected,note]);
  function choose(line: Line) {
    if (line.next === undefined && line.old === undefined) return;
    pick(line);
    report("");
  }
  const stale =
    selected &&
    !lines.some(
      (l) => l.raw === selected.raw && reference(l) === reference(selected),
    );
  const message = selected
    ? (
        "Review " +
        reference(selected) +
        " | Diff " +
        selected.raw.slice(0, 400) +
        " | Request " +
        note.trim()
      ).replace(/[\x00-\x1f\x7f-\x9f]+/g, " ")
    : "";
  function cell(line: Line | undefined, left: boolean) {
    if (!line) return <div />;
    const n = left ? line.old : line.next;
    return (
      <button
        className={line.kind}
        onClick={() => choose(line)}
        title={"Comment on " + reference(line)}
      >
        <small>{n}</small>
        {line.raw.slice(1)}
      </button>
    );
  }
  return (
    <div className="reviewDiff">
      <div className="fileBar">
        <button aria-pressed={!split} onClick={() => toggle(false)}>
          Unified
        </button>
        <button aria-pressed={split} onClick={() => toggle(true)}>
          Side by side
        </button>
        <small>Click a line to comment</small>
      </div>
      {selected && (
        <div className="reviewNote">
          <b>{reference(selected)}</b>
          <code>{selected.raw.slice(0, 400)}</code>
          {stale && (
            <small role="alert">Diff changed. Select the line again.</small>
          )}
          <textarea
            autoFocus
            value={note}
            maxLength={2000}
            aria-label="Line comment"
            placeholder="What should change?"
            onChange={(e) => {
              write(e.target.value);
              report("");
            }}
          />
          <div className="fileBar">
            {reply && (
              <button
                className="primary"
                disabled={!note.trim() || stale}
                onClick={() => {
                  reply(message);
                  pick(undefined);
                  write("");
                }}
              >
                Draft in session
              </button>
            )}
            <button
              disabled={!note.trim()}
              onClick={() =>
                navigator.clipboard.writeText(message).then(
                  () => report("Copied"),
                  () => report("Clipboard unavailable"),
                )
              }
            >
              Copy feedback
            </button>
            <button
              onClick={() => {
                pick(undefined);
                write("");
              }}
            >
              Cancel
            </button>
            <small>{status}</small>
          </div>
        </div>
      )}
      {split ? (
        <div className="splitDiff">
          <b>Before</b>
          <b>After</b>
          {rows.map((row, n) =>
            row.meta ? (
              <div key={n} className="wide">
                {row.meta.raw}
              </div>
            ) : (
              <div key={n} className="pair">
                {cell(row.left, true)}
                {cell(row.right, false)}
              </div>
            ),
          )}
        </div>
      ) : (
        <pre>
          {lines.map((line, i) => (
            <span
              key={i}
              className={line.kind}
              data-old={line.old ?? ""}
              data-new={line.next ?? ""}
              onClick={() => choose(line)}
            >
              {line.raw + "\n"}
            </span>
          ))}
        </pre>
      )}
    </div>
  );
}
