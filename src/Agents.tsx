import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import missionModels from "../src-tauri/src/mission_models.json";

export type Profile = {
  provider: "claude" | "codex";
  model: string;
  effort: string;
};
export type AgentRun = {
  profile: Profile;
  delegate?: Profile;
  memory: boolean;
  task: string;
  auto: boolean;
  relay: boolean;
};
type Catalog = Record<Profile["provider"], string[]>;
const fallback: Catalog = {
  codex: [...new Set(Object.values(missionModels.codex))],
  claude: ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"],
};
const missionLabels = {
  coding: "Coding",
  research: "Research & file lookup",
  simple: "Simple tasks",
  report: "Reports",
  review: "Review & QA",
};
const missionTypes = Object.keys(missionLabels) as (keyof typeof missionLabels)[];
function family(model: string) {
  const name = model.split("-").at(-1)!;
  return name[0].toUpperCase() + name.slice(1);
}
const defaults = {
  main: { provider: "codex", model: missionModels.codex.main, effort: "" } as Profile,
  project: { provider: "claude", model: "", effort: "" } as Profile,
  memory: false,
  auto: false,
};
export function load(): typeof defaults {
  try {
    const settings = {
      ...defaults,
      ...JSON.parse(localStorage.getItem("agentProfiles") || "{}"),
    };
    if (settings.main?.provider === "codex" && !settings.main.model) {
      settings.main = { ...settings.main, model: missionModels.codex.main };
    }
    return settings;
  } catch {
    return defaults;
  }
}

export function Agents({
  folder,
  close,
  start,
}: {
  folder: string;
  close: () => void;
  start: (path: string, agent: AgentRun) => void;
}) {
  const profiles = useRef<HTMLFormElement>(null);
  const [settings, setSettings] = useState(load);
  const [catalog, setCatalog] = useState<Catalog>();
  const [checks,setChecks] = useState<{name:string; version:string; tested:boolean; missing:string[]}[]>([]);
  const [custom, setCustom] = useState(false);
  useEffect(() => {
    invoke<typeof checks>("cli_checks").then(setChecks).catch(()=>setChecks([{name:"CLI",version:"",tested:false,missing:[]}]));
    invoke<Catalog>("agent_models")
      .then(setCatalog)
      .catch(() => setCatalog({ codex: [], claude: [] }));
  }, []);
  const provider = settings.main.provider;
  const cached = catalog?.[provider];
  const models = cached?.length ? cached : fallback[provider];
  const [path, setPath] = useState(folder);
  const [task, setTask] = useState("");
  const [manual, setManual] = useState(false);
  const [role, setRole] = useState<"main" | "project">("main");
  const [missionType, setMissionType] = useState<keyof typeof missionLabels>("coding");
  const routes = missionModels[settings.project.provider];
  const [relay, setRelay] = useState(true);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  function change(update: Partial<typeof defaults>) {
    setSaved(false);
    setSettings({ ...settings, ...update });
  }
  async function save() {
    try {
      await invoke("room_worker_default", { profile: settings.project, initialize: false });
      localStorage.setItem("agentProfiles", JSON.stringify(settings));
      setError("");
      setSaved(true);
    } catch (e) {
      setError(String(e));
    }
  }
  async function browse() {
    try {
      const dir = await invoke<string | null>("choose_project");
      if (dir) setPath(dir);
    } catch (e) {
      setError(String(e));
    }
  }
  return (
    <dialog
      className="agentSettings"
      ref={(el) => {
        if (el && !el.open) el.showModal();
      }}
      onClose={close}
      aria-label="Agent settings"
    >
      <div className="row">
        <h2>Agent settings</h2>
        <button onClick={close}>Close</button>
      </div>
      <details>
        <summary>CLI compatibility · {checks.length ? checks.some(c=>!c.tested||c.missing.length)?"Check setup":"Checked":"Checking…"}</summary>
        {checks.map(c=><p key={c.name}>{c.name} · {c.version||"Unavailable or timed out"}{c.version&&!c.tested?" · Untested version":""}{!!c.missing.length&&" · Missing from help "+c.missing.join(", ")}</p>)}
        <p>Claude workers use your CLI permissions. Writes and commands may be denied. Missing schema options use prompt-based JSON.</p>
      </details>
      <div className="ranges" aria-label="Agent actions">
        <button aria-pressed={!manual} onClick={() => setManual(false)}>
          Defaults
        </button>
        <button
          aria-pressed={manual}
          onClick={() => {
            if (!settings.main.model && !custom) {
              setRole("project");
              setManual(true);
            } else if (profiles.current?.reportValidity()) setManual(true);
          }}
        >
          New agent run
        </button>
      </div>
      <form
        hidden={manual}
        ref={profiles}
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        {(["main", "project"] as const).map((key) => {
          const profile = settings[key];
          const update = (patch: Partial<Profile>) =>
            change({ [key]: { ...profile, ...patch } });
          return (
            <fieldset key={key}>
              <legend>{key === "main" ? "Main agent" : "Mission"}</legend>
              <label>
                Provider
                <select
                  value={profile.provider}
                  onChange={(e) => {
                    if (key === "main") setCustom(false);
                    update({
                      provider: e.target.value as Profile["provider"],
                      model: key === "main" && e.target.value === "codex" ? missionModels.codex.main : "",
                      effort: "",
                    });
                  }}
                >
                  <option value="codex">Codex</option>
                  <option value="claude">Claude Code</option>
                </select>
              </label>
              {key === "main" ? (
                <label>
                  Model
                  <select
                    required
                    aria-label="Main agent model"
                    value={custom ? "@custom" : profile.model}
                    onChange={(e) => {
                      const next = e.target.value;
                      setCustom(next === "@custom");
                      update({
                        model: next === "@custom" ? "" : next,
                        effort: "",
                      });
                    }}
                  >
                    <option disabled value="">
                      Choose a model
                    </option>
                    {models.map((id) => (
                      <option key={id} value={id}>
                        {id}
                      </option>
                    ))}
                    {!custom &&
                      profile.model &&
                      !models.includes(profile.model) && (
                        <option value={profile.model}>
                          {profile.model} (saved)
                        </option>
                      )}
                    <option value="@custom">Custom ID…</option>
                  </select>
                </label>
              ) : (
                <label>
                  Model ID
                  <input
                    pattern="[a-zA-Z0-9][a-zA-Z0-9._:\/\-]*"
                    maxLength={128}
                    placeholder="Auto by role"
                    value={profile.model}
                    onChange={(e) => update({ model: e.target.value })}
                  />
                </label>
              )}
              <label>
                Effort
                <select
                  value={profile.effort}
                  onChange={(e) => update({ effort: e.target.value })}
                >
                  <option value="">CLI default</option>
                  {["low", "medium", "high", "xhigh", "max"].map((x) => (
                    <option key={x}>{x}</option>
                  ))}
                </select>
              </label>
              {key === "main" && custom && (
                <label className="customModel">
                  Custom model ID
                  <input
                    required
                    pattern="[a-zA-Z0-9][a-zA-Z0-9._:\/\-]*"
                    maxLength={128}
                    value={profile.model}
                    onChange={(e) => update({ model: e.target.value })}
                  />
                </label>
              )}
            </fieldset>
          );
        })}
        <small>
          {cached?.length
            ? "Main models come from the local CLI catalog."
            : "Showing fallback models until a local CLI catalog is available."}{" "}
          Availability and effort levels depend on your account and model.
        </small>
        <div className="missionDefaults">
          <b>{settings.project.model ? "Pinned mission model · " + settings.project.model :
            (settings.project.provider === "claude" ? "Claude" : "Codex") + " defaults by role"}</b>
          {settings.project.model ? <small>Clear the model ID to restore role defaults.</small> :
            <div>{missionTypes.map((type) =>
              <span key={type} title={routes[type]}>{missionLabels[type]}<strong>{family(routes[type])}</strong></span>
            )}</div>}
          <small>Automatic Main reviews use {provider === "claude" ? "Opus" : settings.main.model || "the selected Main model"}.</small>
        </div>
        <label>
          <input
            type="checkbox"
            checked={settings.auto}
            onChange={(e) => change({ auto: e.target.checked })}
          />{" "}
          Let Main fill blank model and effort for legacy schedules and direct
          CLI runs
        </label>
        <label>
          <input
            type="checkbox"
            checked={settings.memory}
            onChange={(e) => change({ memory: e.target.checked })}
          />{" "}
          Enable SQLite memory before Main setup and read-only Markdown exports for managed projects
        </label>
        {error && <div role="alert">{error}</div>}
        <div className="row">
          <small>Mission defaults apply across projects unless overridden.</small>
          <button disabled={!settings.main.model}>
            {saved ? "Saved" : "Save defaults"}
          </button>
        </div>
      </form>
      <form
        hidden={!manual}
        onSubmit={(e) => {
          e.preventDefault();
          if (role === "main" && !settings.main.model) return;
          const missionModel = routes[missionType];
          const project = !settings.project.model
            ? { ...settings.project, model: missionModel, effort: missionModel === "haiku" ? "" : settings.project.effort }
            : settings.project;
          start(path, {
            profile: role === "main" ? settings.main : project,
            delegate: role === "main" ? project : undefined,
            task,
            memory: settings.memory,
            auto: settings.auto,
            relay: role === "main" && relay,
          });
        }}
      >
        <div className="row">
          <h3>New agent run</h3>
          <select
            aria-label="Start as"
            value={role}
            onChange={(e) => setRole(e.target.value as typeof role)}
          >
            <option disabled={!settings.main.model} value="main">
              Main → Project
              {!settings.main.model ? " (choose a model first)" : ""}
            </option>
            <option value="project">Project only</option>
          </select>
        </div>
        <div className="row">
          <input
            aria-label="Agent project"
            required
            pattern="/.*"
            value={path}
            placeholder="/path/to/project"
            onChange={(e) => setPath(e.target.value)}
          />
          <button type="button" onClick={browse}>
            Browse…
          </button>
        </div>
        {!settings.project.model && (
          <label>Mission type
            <select aria-label="Mission type" value={missionType}
              onChange={(e) => setMissionType(e.target.value as keyof typeof missionLabels)}>
              {missionTypes.map((type) => <option key={type} value={type}>
                {missionLabels[type]} · {family(routes[type])}
              </option>)}
            </select>
          </label>
        )}
        <textarea
          aria-label="Agent task"
          required
          maxLength={4000}
          rows={3}
          placeholder="What should the agent do?"
          value={task}
          onChange={(e) => setTask(e.target.value)}
        />
        {role === "main" && (
          <label>
            <input
              type="checkbox"
              checked={relay}
              onChange={(e) => setRelay(e.target.checked)}
            />{" "}
            Dashboard mission · run Main → Project → Main as separate CLI calls
            using the selected profiles. Claude reviews use Opus.
          </label>
        )}
        {error && <div role="alert">{error}</div>}
        <small>
          {role === "main"
            ? (relay
                ? "Dashboard will send the plan to "
                : "Main will be asked to invoke ") +
              settings.project.provider +
              " in this folder. Both providers may receive project data and incur usage."
            : "Sends this task to the project CLI."}{" "}
          Use trusted folders only. Task text and results may appear in process
          arguments.
        </small>
        <button
          className="primary"
          disabled={!path.startsWith("/") || !task.trim()}
        >
          Start {settings[role].provider} &amp; send task
        </button>
      </form>
    </dialog>
  );
}
