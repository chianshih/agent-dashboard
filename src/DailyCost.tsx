import { useEffect, useState, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { StatusLine } from "./Metrics";

type Total = {
  drafts: number;
  draft_usd: number;
  usd: number;
  priced: number;
  skipped: number;
  days: number[];
  projects: Record<string, number>;
};
type Period = "Today" | "Week" | "Month";
function dates(period: Period) {
  const date = new Date();
  date.setHours(0, 0, 0, 0);
  const last = date.getTime();
  if (period === "Month") date.setDate(1);
  if (period === "Week")
    date.setDate(date.getDate() - ((date.getDay() + 6) % 7));
  const result: number[] = [];
  while (date.getTime() <= last) {
    result.push(date.getTime() / 1000);
    date.setDate(date.getDate() + 1);
  }
  result.push(date.getTime() / 1000);
  return result;
}
const money = (n: number) => {
  if (n > 0 && n < 0.000001) return "<$0.000001";
  return "$" + n.toFixed(6).replace(/(\.\d{2}\d*?)0+$/, "$1");
};
const day = (t: number) =>
  new Date(t * 1000).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });

export function DailyCost({ limits }: { limits?: StatusLine }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [period, setPeriod] = useState<Period>("Today");
  const [visible, setVisible] = useState(false);
  const [revision, refreshUsage] = useState(0);
  useEffect(() => {
    const refresh = () => refreshUsage(n => n + 1);
    window.addEventListener("dashboard-usage", refresh);
    return () => window.removeEventListener("dashboard-usage", refresh);
  }, []);
  const [today, setToday] = useState<Total>();
  const [report, setReport] = useState<{ data: Total; dates: number[] }>();
  const [error, setError] = useState("");
  const [failure, setFailure] = useState("");
  useEffect(() => {
    let stopped = false,
      timer = 0;
    async function refresh() {
      const boundaries = dates("Today");
      try {
        const data = await invoke<Total>("daily_cost", { boundaries });
        if (!stopped) {
          setToday(data);
          setError("");
        }
      } catch (e) {
        if (!stopped) setError(String(e));
      } finally {
        if (!stopped)
          timer = window.setTimeout(
            refresh,
            Math.max(
              500,
              Math.min(30000, boundaries[1] * 1000 - Date.now() + 100),
            ),
          );
      }
    }
    refresh();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [revision]);
  useEffect(() => {
    if (!visible) return;
    let stopped = false;
    setFailure("");
    const boundaries = dates(period);
    invoke<Total>("daily_cost", { boundaries })
      .then((data) => {
        if (!stopped) setReport({ data, dates: boundaries });
      })
      .catch((e) => {
        if (!stopped) setFailure(String(e));
      });
    return () => {
      stopped = true;
    };
  }, [visible, period, today]);
  const peak = Math.max(0.00001, ...(report?.data.days ?? []));
  return (
    <>
      <button
        className="today"
        title={error || "Open usage dashboard"}
        aria-haspopup="dialog"
        onClick={() => {
          setVisible(true);
          dialog.current?.showModal();
        }}
      >
        Today · est. USD<b>{error || !today ? "—" : money(today.usd)}</b>
        {today && today.skipped > 0 && !error && <em>Partial</em>}
      </button>
      <dialog
        ref={dialog}
        className="usage"
        aria-labelledby="cost-title"
        onClose={() => {
          setVisible(false);
          setReport(undefined);
        }}
      >
        <div className="row">
          <h2 id="cost-title">Usage and estimated cost</h2>
          <button onClick={() => dialog.current?.close()}>Done</button>
        </div>
        <div className="ranges">
          {(["Today", "Week", "Month"] as const).map((p) => (
            <button
              key={p}
              aria-pressed={p === period}
              onClick={() => {
                if (p !== period) {
                  setReport(undefined);
                  setPeriod(p);
                }
              }}
            >
              {p}
            </button>
          ))}
        </div>
        {failure ? (
          <p role="alert">{failure}</p>
        ) : !report ? (
          <p>Reading local usage…</p>
        ) : (
          <>
            <div className="amount">
              {money(report.data.usd)}{" "}
              <small>Est. USD · {report.data.priced} messages</small>
            </div>
            <p>
              {day(report.dates[0])} – {day(report.dates.at(-2)!)} · Local time{" "}
              {report.data.skipped > 0 &&
                " · Partial: " + report.data.skipped + " unpriced messages"}
            </p>
            {report.data.days.length > 1 && (
              <div className="bars">
                {report.data.days.map((n, i) => (
                  <div
                    key={i}
                    tabIndex={0}
                    title={day(report.dates[i]) + " · " + money(n)}
                    aria-label={day(report.dates[i]) + " " + money(n)}
                  >
                    <i style={{ height: Math.max(2, (100 * n) / peak) }} />
                    <small>{new Date(report.dates[i] * 1000).getDate()}</small>
                  </div>
                ))}
              </div>
            )}
            {report.data.drafts > 0 && <p className="draftCost">
              Git commit messages · {report.data.drafts} generated · {money(report.data.draft_usd)} included
            </p>}
            <h3>Project breakdown</h3>
            {!report.data.priced && <p>No priced messages in this period.</p>}
            {Object.entries(report.data.projects)
              .sort((a, b) => b[1] - a[1])
              .map(([path, n]) => (
                <div className="spend" key={path}>
                  <div title={path}>{path}</div>
                  <progress max={report.data.usd || 1} value={n} />
                  <strong>{money(n)}</strong>
                </div>
              ))}
          </>
        )}
        <h3>Subscription usage · active Claude tab</h3>
        <p>
          5 hours {limits?.five ?? "—"}　7 days {limits?.week ?? "—"}
        </p>
        <p>
          Includes local Claude transcripts, subagents and Git message generation
          with Claude or Codex. Other Codex sessions are excluded. Estimated
          API costs may differ from actual billing.
        </p>
      </dialog>
    </>
  );
}
