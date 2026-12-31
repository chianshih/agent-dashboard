export type Status =
  | "Failed"
  | "Permission"
  | "Completed"
  | "Starting"
  | "Working"
  | "Waiting"
  | "Idle"
  | "Ended"
  | "Error";

export type Signal = [state: string, time: number, tool: string, hook: boolean];
const signals: Record<string, Status> = {
  working: "Working",
  running: "Working",
  busy: "Working",
  waiting: "Waiting",
  waiting_for_input: "Waiting",
  needs_input: "Waiting",
  permission: "Permission",
  permission_prompt: "Permission",
  waiting_for_permission: "Permission",
  error: "Failed",
  failed: "Failed",
  ended: "Ended",
  idle: "Idle",
};

export function sessionState(
  raw: Status | undefined,
  activity: Signal | undefined,
  previous: { state: Status; since: number } | undefined,
  now: number,
): Status {
  if (raw === "Ended" || raw === "Error") return raw;
  const [signal, at, , hook] = activity ?? ["", 0, "", false];
  const fresh = hook && at <= now && now - at < 30000;
  if (!fresh && (raw === "Failed" || raw === "Permission" || raw === "Waiting"))
    return raw;
  const state =
    (!hook || fresh ? signals[signal] : undefined) ?? raw ?? "Starting";
  if (
    state === "Idle" &&
    (previous?.state === "Working" ||
      (previous?.state === "Completed" && now - previous.since < 30000))
  )
    return "Completed";
  return state;
}
