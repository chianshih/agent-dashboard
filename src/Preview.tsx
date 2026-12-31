import { useEffect, useRef, useState, useMemo } from "react";
import Markdown from "react-markdown";
import gfm from "remark-gfm";
import hljs from "highlight.js/lib/common";
import "highlight.js/styles/github-dark.css";

function Picture({ blob, alt }: { blob: Blob; alt: string }) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    const src = URL.createObjectURL(blob);
    setUrl(src);
    return () => URL.revokeObjectURL(src);
  }, [blob]);
  return url ? <img src={url} alt={alt} /> : null;
}
function Diagram({ source }: { source: string }) {
  const [svg, render] = useState<Blob>();
  const [error, fail] = useState("");
  useEffect(() => {
    let live = true;
    const timer = setTimeout(async () => {
      try {
        if (source.length > 30000) throw Error("Diagram exceeds preview limit");
        const { default: mermaid } = await import("mermaid");
        if (!live) return;
        mermaid.initialize({
          startOnLoad: false,
          securityLevel: "strict",
          theme: "dark",
          flowchart: { htmlLabels: false },
          suppressErrorRendering: true,
        });
        const { svg } = await mermaid.render(
          "m" + crypto.randomUUID().replaceAll("-", ""),
          source,
        );
        if (live) {
          render(new Blob([svg], { type: "image/svg+xml" }));
          fail("");
        }
      } catch (e) {
        if (live) fail(String(e));
      }
    }, 300);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [source]);
  return error ? (
    <span role="alert">{error}</span>
  ) : svg ? (
    <Picture blob={svg} alt="Mermaid diagram" />
  ) : (
    <span>Rendering diagram…</span>
  );
}
function Pdf({ bytes }: { bytes: ArrayBuffer }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [page, go] = useState(1);
  const [count, total] = useState(0);
  const [error, fail] = useState("");
  const [pdf, setPdf] = useState<import("pdfjs-dist").PDFDocumentProxy>();
  useEffect(() => {
    let live = true;
    let task: import("pdfjs-dist").PDFDocumentLoadingTask | undefined;
    (async () => {
      const lib = await import("pdfjs-dist");
      // Use the bundled worker module on the main thread in Tauri's custom protocol.
      const worker = await import("pdfjs-dist/build/pdf.worker.min.mjs");
      if (!live) return;
      Object.assign(globalThis, { pdfjsWorker: worker });
      task = lib.getDocument({
        data: bytes.slice(0),
        isEvalSupported: false,
        useSystemFonts: true,
      });
      const doc = await task.promise;
      if (live) {
        total(doc.numPages);
        setPdf(doc);
      }
    })().catch((e) => {
      if (live) fail(String(e));
    });
    return () => {
      live = false;
      void task?.destroy();
    };
  }, [bytes]);
  useEffect(() => {
    if (!pdf) return;
    let live = true;
    let rendering: import("pdfjs-dist").RenderTask | undefined;
    pdf
      .getPage(page)
      .then((p) => {
        if (!live) return;
        const size = p.getViewport({ scale: 1 });
        const viewport = p.getViewport({
          scale: Math.min(2, 2400 / Math.max(size.width, size.height)),
        });
        const el = canvas.current!;
        el.width = viewport.width;
        el.height = viewport.height;
        rendering = p.render({ canvasContext: el.getContext("2d")!, viewport });
        return rendering.promise;
      })
      .catch((e) => {
        if (live) fail(String(e));
      });
    return () => {
      live = false;
      rendering?.cancel();
    };
  }, [page, pdf]);
  return error ? (
    <p role="alert">{error}</p>
  ) : (
    <>
      <div className="fileBar">
        <button disabled={page === 1} onClick={() => go(page - 1)}>
          Previous
        </button>
        {count ? page + " / " + count : "Loading PDF…"}
        <button disabled={page >= count} onClick={() => go(page + 1)}>
          Next
        </button>
      </div>
      <canvas ref={canvas} aria-label="PDF preview" />
    </>
  );
}
function Code({ text, lang, line }: { text: string; lang: string; line?: number }) {
  const [query, search] = useState("");
  const [index, go] = useState(0);
  const code = useRef<HTMLPreElement>(null);
  const result = useMemo(
    () =>
      text.length < 150000 && hljs.getLanguage(lang)
        ? hljs.highlight(text, { language: lang }).value
        : undefined,
    [text, lang],
  );
  const lines = useMemo(() => text.split("\n"), [text]);
  const matches = useMemo(
    () =>
      query
        ? lines.flatMap((s, n) =>
            s.toLowerCase().includes(query.toLowerCase()) ? [n] : [],
          )
        : [],
    [query, lines],
  );
  const selected = !query&&line ? line-1 : matches[index];
  useEffect(() => {
    if (selected !== undefined && code.current) {
      const el = code.current;
      el.scrollTop =
        selected * parseFloat(getComputedStyle(el).lineHeight) -
        el.clientHeight / 3;
    }
  }, [selected]);
  return (
    <div className="codeViewer">
      <div className="fileBar">
        <input
          type="search"
          placeholder="Find in file"
          value={query}
          onChange={(e) => {
            search(e.target.value);
            go(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && matches.length)
              go((index + 1) % matches.length);
          }}
        />
        {matches.length ? (
          <>
            <small>
              Line {selected + 1} · {index + 1}/{matches.length}
            </small>
            <button
              onClick={() => go((index + matches.length - 1) % matches.length)}
            >
              ↑
            </button>
            <button onClick={() => go((index + 1) % matches.length)}>↓</button>
          </>
        ) : query ? (
          "No matches"
        ) : (
          line ? "Line "+line : lang
        )}
      </div>
      <pre ref={code}>
        <span className="gutter">{lines.map((_, n) => n + 1).join("\n")}</span>
        {result !== undefined ? (
          <code dangerouslySetInnerHTML={{ __html: result }} />
        ) : (
          <code>{text}</code>
        )}
        {selected !== undefined && <i style={{ top: selected * 1.6 + "em" }} />}
      </pre>
    </div>
  );
}
export default function Preview({
  line,
  bytes,
  text,
  path,
}: {
  line?: number;
  bytes?: ArrayBuffer;
  text: string;
  path: string;
}) {
  const ext = path.split(".").at(-1)!.toLowerCase();
  const image = useMemo(
    () =>
      bytes && ext !== "pdf"
        ? new Blob([bytes], { type: "image/" + (ext === "jpg" ? "jpeg" : ext) })
        : undefined,
    [bytes, ext],
  );
  if (image) return <Picture blob={image} alt={path} />;
  if (bytes) return <Pdf bytes={bytes} />;
  if (line) return <Code text={text} lang={ext} line={line} />;
  if (["mermaid", "mmd"].includes(ext)) return <Diagram source={text} />;
  if (["md", "markdown", "mdx"].includes(ext) && text.length < 300000)
    return (
      <div className="markdown">
        <Markdown
          remarkPlugins={[gfm]}
          skipHtml
          components={{
            a: ({ children }) => <span>{children}</span>,
            img: ({ alt }) => <span>{alt}</span>,
            code: ({ className, children }) =>
              className === "language-mermaid" ? (
                <Diagram source={String(children)} />
              ) : (
                <code>{children}</code>
              ),
          }}
        >
          {text}
        </Markdown>
      </div>
    );
  return <Code lang={ext} text={text} />;
}
