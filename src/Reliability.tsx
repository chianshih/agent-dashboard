import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Sample = {
  role: string;
  model: string;
  provider: string;
  total: number;
  completed: number;
  interrupted: number;
  blocked: number;
  failed: number;
  avg_ms: number | null;
  repairs: number;
  resumes: number;
  retries: number;
  timeouts: number;
  idle: number;
  exits: number;
  invalid: number;
  reviews: number;
};

export function Reliability({ project }: { project: number }) {
  const [rows, setRows] = useState<Sample[]>();
  const [error, fail] = useState("");
  function load() {
    fail("");
    invoke<Sample[]>("project_room", {
      project,
      action: "reliability",
      args: {},
    })
      .then(setRows)
      .catch((e) => fail(String(e)));
  }
  return (
    <details
      onToggle={(e) => {
        if (e.currentTarget.open) load();
      }}
    >
      <summary>Mission reliability</summary>
      <p>
        Finished missions, including archived work. Time includes recorded
        worker and review calls.
      </p>
      <button onClick={load}>Refresh</button>
      {error && <p role="alert">{error}</p>}
      {rows?.length === 0 && <p>No finished missions yet.</p>}
      {rows?.map((r) => {
        const fraction = (n: number) =>
          n + " (" + Math.round((100 * n) / r.total) + "%)";
        return (
          <article
            className="assignment"
            key={JSON.stringify([r.role, r.provider, r.model])}
          >
            <b>
              {r.role} · {r.provider} · {r.model || "Default"}
            </b>
            <p>
              {r.total} missions ·{" "}
              {r.avg_ms == null
                ? "No timing data"
                : (r.avg_ms / 1000).toFixed(1) + "s average"}
            </p>
            <p>
              Completed {fraction(r.completed)} · Blocked {fraction(r.blocked)}{" "}
              · Failed {fraction(r.failed)} · Interrupted{" "}
              {fraction(r.interrupted)}
            </p>
            <small>
              Repairs {r.repairs} · Resumes {r.resumes} · Retries {r.retries}
              <br />
              Timeouts {r.timeouts} · Idle stops {r.idle} · CLI exits {r.exits}{" "}
              · Invalid replies {r.invalid} · Review errors {r.reviews}
            </small>
          </article>
        );
      })}
    </details>
  );
}
