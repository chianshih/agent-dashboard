import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export function readStatus(lines: string) {
  for (const line of lines.split("\n").reverse()) {
    const match = line.match(
      /^\s*(?:◆|<>)\s+(.+?)\s*(?:[│|]\s*)?[█░#-]{10}\s+(\d+)%\s*⚠?\s*(\d+[kKmM])?/,
    );
    if (!match) continue;
    const model = match[1].trim();
    return {
      model,
      context: Number(match[2]),
      size: match[3] ?? model.match(/(\d+[KM])\s+context/i)?.[1],
      cost: line.match(/\$\d+\.\d+/)?.[0],
      five: line.match(/5h:(\d+%)/)?.[1],
      week: line.match(/7d:(\d+%)/)?.[1],
    };
  }
}
export type StatusLine = NonNullable<ReturnType<typeof readStatus>>;
type RequestData = {
  model: string | null;
  effort: string | null;
  usage: {
    input_tokens: number;
    output_tokens: number;
    cache_read_input_tokens: number;
    cache_creation_input_tokens: number;
  } | null;
};

export function Metrics({
  session,
  line,
}: {
  session: string;
  line?: StatusLine;
}) {
  const [last, setLast] = useState<RequestData>();
  useEffect(() => {
    let disposed = false;
    let timer = 0;
    async function refresh() {
      try {
        const data = await invoke<RequestData>("last_request", {
          key: session,
        });
        if (!disposed) setLast(data);
      } catch {
        if (!disposed) setLast(undefined);
      } finally {
        if (!disposed) timer = window.setTimeout(refresh, 3500);
      }
    }
    refresh();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [session]);
  const usage = last?.usage;
  const count = (n: number | undefined) => n?.toLocaleString() ?? "—";
  return (
    <div className="metrics">
      <dl>
        <dt>Model</dt>
        <dd title={last?.model ?? undefined}>
          {line?.model || last?.model || "—"}
        </dd>
        <dt>Last turn effort</dt>
        <dd className="effort">{last?.effort || "—"}</dd>
        <dt>Context</dt>
        <dd>
          {line
            ? line.context + "%" + (line.size ? " of " + line.size : "")
            : usage ? count(usage.input_tokens + usage.cache_read_input_tokens + usage.cache_creation_input_tokens) + " tokens" : "—"}
        </dd>
      </dl>
      {line && (
        <progress aria-label="Context used" max={100} value={line.context} />
      )}
      <h3>Usage</h3>
      <dl>
        <dt>Session cost (est.)</dt>
        <dd>{line?.cost ?? "—"}</dd>
        {(line?.five || line?.week) && (
          <>
            <dt>5h / 7d used</dt>
            <dd>
              {line.five ?? "—"} / {line.week ?? "—"}
            </dd>
          </>
        )}
      </dl>
      <h3>Last request · tokens</h3>
      <dl>
        <dt>Input / output</dt>
        <dd>
          {count(usage?.input_tokens)} / {count(usage?.output_tokens)}
        </dd>
        <dt>Cache read</dt>
        <dd>{count(usage?.cache_read_input_tokens)}</dd>
        <dt>Cache write</dt>
        <dd>{count(usage?.cache_creation_input_tokens)}</dd>
      </dl>
    </div>
  );
}
