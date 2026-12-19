// Local API contract v1. The server is the source of truth; this decoder is the
// trust boundary, so every field the UI reads is checked here and nowhere else.
// Unknown fields are ignored so a v1 server can grow without breaking the app.

export const CONTRACT_VERSION = 1;

export type Role = "Main" | "GPU" | "Renderer" | "Utility" | "Crashpad" | "Helper" | "Audio";
export type WindowState =
  | "foreground"
  | "background-visible"
  | "minimized"
  | "hidden"
  | "not-running"
  | "window-not-found"
  | "not-detected";
export type Pressure = "scarce" | "normal" | "plentiful";
export type EventLevel = "info" | "warn" | "error";
export type ErrorCode =
  | "bad_request"
  | "unknown_action"
  | "restore_incomplete"
  | "host_not_allowed"
  | "origin_not_allowed"
  | "state_unavailable"
  | "invalid_token"
  | "not_found"
  | "unknown";

export interface Config {
  enabled: boolean;
  hiddenDelaySeconds: number;
  refreshIntervalMs: number;
  optimizeWhenBackground: boolean;
  optimizeWhenMinimized: boolean;
  optimizeWhenHidden: boolean;
  policy: { minMB: number; maxMB: number };
}

export interface Target {
  pid: number;
  creation: string;
  role: Role;
  subLabel: string | null;
  workingSetMB: number | null;
  privateWorkingSetMB: number | null;
  cpuPercent: number | null;
  pageFaultsDelta: number | null;
  pageFaultsPerSec: number | null;
  capped: boolean;
  manual: boolean;
  limitMB: number | null;
  manualCapMB: number | null;
  defaultCapMB: number;
}

export interface Status {
  helper: { version: string; startedAt: string };
  spotify: {
    rootPid: number | null;
    windowState: WindowState;
    windowStateReason: string;
    hiddenSeconds: number;
    clientForeground: boolean;
    clientStateAgeSeconds: number | null;
  };
  config: Config;
  memory: {
    privateWorkingSet: boolean;
    systemTotalMB: number;
    systemAvailableMB: number;
    pressureLevel: Pressure;
    targets: Target[];
  };
  lastAction: { time: string; applied: number; failures: string[] } | null;
  telemetry: {
    lastRestoreDurationMs: number | null;
    lastRestoreAt: string | null;
    lastRestoreRestored: number;
    lastRestoreFailures: number;
    pageFaultDelta: number | null;
    pageFaultsPerSecond: number | null;
    sampleIntervalMs: number | null;
  };
  lastError: string;
  recentEvents: { time: string; level: EventLevel; message: string }[];
}

/** Every failure the UI can show, typed so states never parse message strings. */
export class ApiError extends Error {
  readonly kind: "network" | "http" | "incompatible" | "decode";
  readonly code: ErrorCode | null;
  readonly status: number | null;

  constructor(
    kind: ApiError["kind"],
    message: string,
    code: ErrorCode | null = null,
    status: number | null = null,
  ) {
    super(message);
    this.name = "ApiError";
    this.kind = kind;
    this.code = code;
    this.status = status;
  }
}

type Obj = Record<string, unknown>;

function fail(path: string): never {
  throw new ApiError("decode", `Unexpected server payload at ${path}.`);
}
function obj(value: unknown, path: string): Obj {
  if (typeof value !== "object" || value === null || Array.isArray(value)) fail(path);
  return value as Obj;
}
function str(value: unknown, path: string): string {
  if (typeof value !== "string") fail(path);
  return value as string;
}
function bool(value: unknown, path: string): boolean {
  if (typeof value !== "boolean") fail(path);
  return value as boolean;
}
function num(value: unknown, path: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) fail(path);
  return value as number;
}
function numOrNull(value: unknown, path: string): number | null {
  return value === null ? null : num(value, path);
}
function strOrNull(value: unknown, path: string): string | null {
  return value === null ? null : str(value, path);
}
function arr(value: unknown, path: string): unknown[] {
  if (!Array.isArray(value)) fail(path);
  return value as unknown[];
}
function oneOf<T extends string>(value: unknown, allowed: readonly T[], path: string): T {
  const text = str(value, path);
  if (!(allowed as readonly string[]).includes(text)) fail(path);
  return text as T;
}

const ROLES: readonly Role[] = ["Main", "GPU", "Renderer", "Utility", "Crashpad", "Helper", "Audio"];
const WINDOW_STATES: readonly WindowState[] = [
  "foreground",
  "background-visible",
  "minimized",
  "hidden",
  "not-running",
  "window-not-found",
  "not-detected",
];
const ERROR_CODES: readonly ErrorCode[] = [
  "bad_request",
  "unknown_action",
  "restore_incomplete",
  "host_not_allowed",
  "origin_not_allowed",
  "state_unavailable",
  "invalid_token",
  "not_found",
  "unknown",
];

/** Gate every payload on the contract version before reading any other field. */
export function checkContract(payload: unknown): Obj {
  const root = obj(payload, "$");
  if (root["contractVersion"] !== CONTRACT_VERSION) {
    throw new ApiError(
      "incompatible",
      `Server contract ${String(root["contractVersion"])} is not supported by this app (expects ${CONTRACT_VERSION}).`,
    );
  }
  return root;
}

export function decodeConfig(value: unknown, path = "config"): Config {
  const c = obj(value, path);
  const policy = obj(c["policy"], `${path}.policy`);
  return {
    enabled: bool(c["enabled"], `${path}.enabled`),
    hiddenDelaySeconds: num(c["hiddenDelaySeconds"], `${path}.hiddenDelaySeconds`),
    refreshIntervalMs: num(c["refreshIntervalMs"], `${path}.refreshIntervalMs`),
    optimizeWhenBackground: bool(c["optimizeWhenBackground"], `${path}.optimizeWhenBackground`),
    optimizeWhenMinimized: bool(c["optimizeWhenMinimized"], `${path}.optimizeWhenMinimized`),
    optimizeWhenHidden: bool(c["optimizeWhenHidden"], `${path}.optimizeWhenHidden`),
    policy: {
      minMB: num(policy["minMB"], `${path}.policy.minMB`),
      maxMB: num(policy["maxMB"], `${path}.policy.maxMB`),
    },
  };
}

function decodeTarget(value: unknown, path: string): Target {
  const t = obj(value, path);
  return {
    pid: num(t["pid"], `${path}.pid`),
    creation: str(t["creation"], `${path}.creation`),
    role: oneOf(t["role"], ROLES, `${path}.role`),
    subLabel: strOrNull(t["subLabel"], `${path}.subLabel`),
    workingSetMB: numOrNull(t["workingSetMB"], `${path}.workingSetMB`),
    privateWorkingSetMB: numOrNull(t["privateWorkingSetMB"], `${path}.privateWorkingSetMB`),
    cpuPercent: numOrNull(t["cpuPercent"], `${path}.cpuPercent`),
    pageFaultsDelta: numOrNull(t["pageFaultsDelta"], `${path}.pageFaultsDelta`),
    pageFaultsPerSec: numOrNull(t["pageFaultsPerSec"], `${path}.pageFaultsPerSec`),
    capped: bool(t["capped"], `${path}.capped`),
    manual: bool(t["manual"], `${path}.manual`),
    limitMB: numOrNull(t["limitMB"], `${path}.limitMB`),
    manualCapMB: numOrNull(t["manualCapMB"], `${path}.manualCapMB`),
    defaultCapMB: num(t["defaultCapMB"], `${path}.defaultCapMB`),
  };
}

export function decodeStatus(payload: unknown): Status {
  const root = checkContract(payload);
  const helper = obj(root["helper"], "helper");
  const spotify = obj(root["spotify"], "spotify");
  const memory = obj(root["memory"], "memory");
  const telemetry = obj(root["telemetry"], "telemetry");
  const lastAction =
    root["lastAction"] === null
      ? null
      : (() => {
          const a = obj(root["lastAction"], "lastAction");
          return {
            time: str(a["time"], "lastAction.time"),
            applied: num(a["applied"], "lastAction.applied"),
            failures: arr(a["failures"], "lastAction.failures").map((f, i) =>
              str(f, `lastAction.failures[${i}]`),
            ),
          };
        })();
  return {
    helper: {
      version: str(helper["version"], "helper.version"),
      startedAt: str(helper["startedAt"], "helper.startedAt"),
    },
    spotify: {
      rootPid: numOrNull(spotify["rootPid"], "spotify.rootPid"),
      windowState: oneOf(spotify["windowState"], WINDOW_STATES, "spotify.windowState"),
      windowStateReason: str(spotify["windowStateReason"], "spotify.windowStateReason"),
      hiddenSeconds: num(spotify["hiddenSeconds"], "spotify.hiddenSeconds"),
      clientForeground: bool(spotify["clientForeground"], "spotify.clientForeground"),
      clientStateAgeSeconds: numOrNull(
        spotify["clientStateAgeSeconds"],
        "spotify.clientStateAgeSeconds",
      ),
    },
    config: decodeConfig(root["config"]),
    memory: {
      privateWorkingSet: bool(memory["privateWorkingSet"], "memory.privateWorkingSet"),
      systemTotalMB: num(memory["systemTotalMB"], "memory.systemTotalMB"),
      systemAvailableMB: num(memory["systemAvailableMB"], "memory.systemAvailableMB"),
      pressureLevel: oneOf(
        memory["pressureLevel"],
        ["scarce", "normal", "plentiful"] as const,
        "memory.pressureLevel",
      ),
      targets: arr(memory["targets"], "memory.targets").map((t, i) =>
        decodeTarget(t, `memory.targets[${i}]`),
      ),
    },
    lastAction,
    telemetry: {
      lastRestoreDurationMs: numOrNull(
        telemetry["lastRestoreDurationMs"],
        "telemetry.lastRestoreDurationMs",
      ),
      lastRestoreAt: strOrNull(telemetry["lastRestoreAt"], "telemetry.lastRestoreAt"),
      lastRestoreRestored: num(telemetry["lastRestoreRestored"], "telemetry.lastRestoreRestored"),
      lastRestoreFailures: num(telemetry["lastRestoreFailures"], "telemetry.lastRestoreFailures"),
      pageFaultDelta: numOrNull(telemetry["pageFaultDelta"], "telemetry.pageFaultDelta"),
      pageFaultsPerSecond: numOrNull(
        telemetry["pageFaultsPerSecond"],
        "telemetry.pageFaultsPerSecond",
      ),
      sampleIntervalMs: numOrNull(telemetry["sampleIntervalMs"], "telemetry.sampleIntervalMs"),
    },
    lastError: str(root["lastError"], "lastError"),
    recentEvents: arr(root["recentEvents"], "recentEvents").map((value, i) => {
      const e = obj(value, `recentEvents[${i}]`);
      return {
        time: str(e["time"], `recentEvents[${i}].time`),
        level: oneOf(e["level"], ["info", "warn", "error"] as const, `recentEvents[${i}].level`),
        message: str(e["message"], `recentEvents[${i}].message`),
      };
    }),
  };
}

export function decodeConfigResponse(payload: unknown): Config {
  return decodeConfig(checkContract(payload)["config"]);
}

/** Action responses carry the full status; decode it instead of refetching. */
export function decodeActionResponse(payload: unknown): Status {
  return decodeStatus(obj(checkContract(payload)["status"], "status"));
}

/** Turn an error payload into a typed ApiError; unknown codes stay unknown. */
export function decodeError(payload: unknown, status: number): ApiError {
  let message = `HTTP ${status}`;
  let code: ErrorCode = "unknown";
  if (typeof payload === "object" && payload !== null) {
    const root = payload as Obj;
    if (typeof root["error"] === "string" && root["error"]) message = root["error"];
    if (
      typeof root["errorCode"] === "string" &&
      (ERROR_CODES as readonly string[]).includes(root["errorCode"])
    ) {
      code = root["errorCode"] as ErrorCode;
    }
    if (
      root["contractVersion"] !== undefined &&
      root["contractVersion"] !== CONTRACT_VERSION
    ) {
      return new ApiError("incompatible", message, code, status);
    }
  }
  return new ApiError("http", message, code, status);
}
