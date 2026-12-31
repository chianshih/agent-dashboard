export type Line = {
  raw: string;
  kind: string;
  old?: number;
  next?: number;
  file: string;
};
type Row = { left?: Line; right?: Line; meta?: Line };
export function parsePatch(text: string, file: string) {
  const lines: Line[] = [],
    rows: Row[] = [];
  let before = 0,
    after = 0,
    inside = false,
    path = file;
  let removed: Line[] = [],
    added: Line[] = [];
  function flush() {
    for (let i = 0; i < Math.max(removed.length, added.length); i++)
      rows.push({ left: removed[i], right: added[i] });
    removed = [];
    added = [];
  }
  for (const raw of text.split("\n")) {
    const line: Line = { raw, file: path, kind: "meta" };
    const hunk = path && raw.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)/);
    if (raw.startsWith("diff --git ")) {
      inside = false;
      line.kind = "fileHead";
      path = file;
    }
    if (!inside && !file && /^(--- a|\+\+\+ b)\//.test(raw))
      path = raw.slice(6).trimEnd();
    if (hunk) {
      before = +hunk[1];
      after = +hunk[2];
      inside = true;
      line.kind = "hunk";
    } else if (inside && raw.startsWith("+")) {
      line.next = after++;
      line.kind = "added";
    } else if (inside && raw.startsWith("-")) {
      line.old = before++;
      line.kind = "removed";
    } else if (inside && raw.startsWith(" ")) {
      line.old = before++;
      line.next = after++;
      line.kind = "context";
    }
    lines.push(line);
    if (line.kind === "removed") {
      if (added.length) flush();
      removed.push(line);
    } else if (line.kind === "added") added.push(line);
    else {
      flush();
      rows.push(
        line.kind === "context" ? { left: line, right: line } : { meta: line },
      );
    }
  }
  flush();
  return { lines, rows };
}
