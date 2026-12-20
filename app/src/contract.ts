// Every field the UI reads is checked here. Unknown fields are ignored.

export const API_VERSION = 2;

export type Role = "Main" | "GPU" | "Renderer" | "Utility" | "Crashpad" | "Helper" | "Audio";
export type WindowState =
  | "foreground"
  | "background-visible"
  | "minimized"
  | "hidden"
  | "not-running"
  | "window-not-found"
  | "not-detected";
type Pressure = "scarce" | "normal" | "plentiful";
export type EventLevel = "info" | "warn" | "error";
type Architecture = "x64" | "arm64" | "unknown";
// Only the codes the UI distinguishes; any other code decodes as unknown.
type ErrorCode =
  | "bad_request"
  | "unknown_action"
  | "restore_incomplete"
  | "state_unavailable"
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
  pageFaultsPerSec: number | null;
  capped: boolean;
  manual: boolean;
  limitMB: number | null;
  roleManualCapMB: number | null;
  tagManualCapMB: number | null;
  defaultCapMB: number;
}

export interface Status {
  helper: { version: string; commit: string; startedAt: string; architecture: Architecture; windowsVersion: string };
  spotify: {
    version: string;
    windowState: WindowState;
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
  measurements: {
    lastRestoreDurationMs: number | null;
    lastRestoreRestored: number;
    lastRestoreFailures: number;
    pageFaultsPerSecond: number | null;
  };
  lastError: string;
  recentEvents: { time: string; level: EventLevel; message: string }[];
}

export class ApiError extends Error {
  readonly kind: "network" | "http" | "incompatible" | "decode";
  readonly code: ErrorCode | null;

  constructor(kind: ApiError["kind"], message: string, code: ErrorCode | null = null) {
    super(message);
    this.kind = kind;
    this.code = code;
  }
}

type Obj = Record<string, unknown>;

function fail(path: string): never {
  throw new ApiError("decode", `Bad payload at ${path}.`);
}
function obj(value: unknown, path: string): Obj {
  if (typeof value !== "object" || value === null || Array.isArray(value)) fail(path);
  return value as Obj;
}
// Field readers take the parent object, key and parent path, so call sites
// name each field once and error paths stay exact.
function str(value: Obj, key: string, path: string): string {
  const field = value[key];
  if (typeof field !== "string") fail(`${path}.${key}`);
  return field;
}
function bool(value: Obj, key: string, path: string): boolean {
  const field = value[key];
  if (typeof field !== "boolean") fail(`${path}.${key}`);
  return field;
}
function numIn(value: Obj, key: string, path: string, min: number, max: number): number {
  const field = value[key];
  if (typeof field !== "number" || !Number.isFinite(field) || field < min || field > max)
    fail(`${path}.${key}`);
  return field as number;
}
function intIn(value: Obj, key: string, path: string, min: number, max: number): number {
  const n = numIn(value, key, path, min, max);
  if (!Number.isInteger(n)) fail(`${path}.${key}`);
  return n;
}
function numOrNullIn(
  value: Obj, key: string, path: string, min: number, max: number,
): number | null {
  return value[key] === null ? null : numIn(value, key, path, min, max);
}
function arr(value: Obj, key: string, path: string): unknown[] {
  const field = value[key];
  if (!Array.isArray(field)) fail(`${path}.${key}`);
  return field;
}
function oneOf<T extends string>(value: Obj, key: string, allowed: readonly T[], path: string): T {
  const text = str(value, key, path);
  if (!(allowed as readonly string[]).includes(text))
    throw new ApiError("incompatible", `Unknown ${path}.${key}: ${text}.`);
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
  "state_unavailable",
  "unknown",
];

export function checkResponse(payload: unknown): Obj {
  const root = obj(payload, "$");
  if (root["ok"] === false) throw decodeError(root, null);
  if (root["ok"] !== true) fail("$.ok");
  if (root["contractVersion"] !== API_VERSION) {
    throw new ApiError("incompatible", "Dashboard and memory program don't match.");
  }
  return root;
}

function decodeConfig(value: unknown, path = "config"): Config {
  const c = obj(value, path);
  const policy = obj(c["policy"], `${path}.policy`);
  const minMB = intIn(policy, "minMB", `${path}.policy`, 1, 65536);
  const config: Config = {
    enabled: bool(c, "enabled", path),
    // Server clamps (Runtime.rs): delay 0.5-60 s, refresh 250-10000 ms.
    hiddenDelaySeconds: numIn(c, "hiddenDelaySeconds", path, 0.5, 60),
    refreshIntervalMs: intIn(c, "refreshIntervalMs", path, 250, 10000),
    optimizeWhenBackground: bool(c, "optimizeWhenBackground", path),
    optimizeWhenMinimized: bool(c, "optimizeWhenMinimized", path),
    optimizeWhenHidden: bool(c, "optimizeWhenHidden", path),
    policy: { minMB, maxMB: intIn(policy, "maxMB", `${path}.policy`, minMB, 65536) },
  };
  if (!config.optimizeWhenBackground && !config.optimizeWhenMinimized && !config.optimizeWhenHidden)
    fail(path);
  return config;
}

function capOrNull(value: Obj, key: string, path: string, policy: Config["policy"]): number | null {
  return value[key] === null ? null : intIn(value, key, path, policy.minMB, policy.maxMB);
}

function decodeTarget(value: unknown, path: string, policy: Config["policy"]): Target {
  const t = obj(value, path);
  return {
    pid: intIn(t, "pid", path, 1, 4294967295),
    creation: str(t, "creation", path),
    role: oneOf(t, "role", ROLES, path),
    subLabel: t["subLabel"] === null ? null : str(t, "subLabel", path),
    workingSetMB: numOrNullIn(t, "workingSetMB", path, 0, 1048576),
    privateWorkingSetMB: numOrNullIn(t, "privateWorkingSetMB", path, 0, 1048576),
    cpuPercent: numOrNullIn(t, "cpuPercent", path, 0, 100),
    pageFaultsPerSec: numOrNullIn(t, "pageFaultsPerSec", path, 0, Infinity),
    capped: bool(t, "capped", path),
    manual: bool(t, "manual", path),
    limitMB: t["limitMB"] === null ? null : intIn(t, "limitMB", path, 1, policy.maxMB),
    roleManualCapMB: capOrNull(t, "roleManualCapMB", path, policy),
    tagManualCapMB: capOrNull(t, "tagManualCapMB", path, policy),
    defaultCapMB: intIn(t, "defaultCapMB", path, 1, policy.maxMB),
  };
}

export function decodeStatus(payload: unknown): Status {
  const root = checkResponse(payload);
  const helper = obj(root["helper"], "helper");
  const spotify = obj(root["spotify"], "spotify");
  const memory = obj(root["memory"], "memory");
  const measurements = obj(root["telemetry"], "telemetry");
  const config = decodeConfig(root["config"]);
  const version = str(helper, "version", "helper");
  // An unknown architecture only loses the matching-installer download;
  // the update screen falls back to the release page.
  const arch = str(helper, "architecture", "helper");
  if (!version) fail("helper.version");
  const rawTargets = arr(memory, "targets", "memory");
  return {
    helper: {
      version,
      // Absent from an older server; anything that is not a full commit
      // hash reads as unknown, never as a different build.
      commit: typeof helper["commit"] === "string" && /^[0-9a-f]{40}$/i.test(helper["commit"])
        ? helper["commit"].toLowerCase()
        : "",
      startedAt: str(helper, "startedAt", "helper"),
      architecture: arch === "x64" || arch === "arm64" ? arch : "unknown",
      windowsVersion: typeof helper["windowsVersion"] === "string" && helper["windowsVersion"] ? helper["windowsVersion"] : "unknown",
    },
    spotify: {
      version: spotify["version"] === null ? "unknown" : str(spotify, "version", "spotify") || fail("spotify.version"),
      windowState: oneOf(spotify, "windowState", WINDOW_STATES, "spotify"),
      hiddenSeconds: numIn(spotify, "hiddenSeconds", "spotify", 0, Infinity),
      clientForeground: bool(spotify, "clientForeground", "spotify"),
      clientStateAgeSeconds: numOrNullIn(spotify, "clientStateAgeSeconds", "spotify", 0, Infinity),
    },
    config,
    memory: {
      privateWorkingSet: bool(memory, "privateWorkingSet", "memory"),
      systemTotalMB: numIn(memory, "systemTotalMB", "memory", 0, 1048576),
      systemAvailableMB: numIn(memory, "systemAvailableMB", "memory", 0, 1048576),
      pressureLevel: oneOf(memory, "pressureLevel", ["scarce", "normal", "plentiful"] as const, "memory"),
      targets: rawTargets.map((t, i) =>
        decodeTarget(t, `memory.targets[${i}]`, config.policy),
      ),
    },
    measurements: {
      lastRestoreDurationMs: numOrNullIn(measurements, "lastRestoreDurationMs", "telemetry", 0, Infinity),
      lastRestoreRestored: intIn(measurements, "lastRestoreRestored", "telemetry", 0, 100000),
      lastRestoreFailures: intIn(measurements, "lastRestoreFailures", "telemetry", 0, 100000),
      pageFaultsPerSecond: numOrNullIn(measurements, "pageFaultsPerSecond", "telemetry", 0, Infinity),
    },
    lastError: str(root, "lastError", "$"),
    recentEvents: arr(root, "recentEvents", "$").map((value, i) => {
      const e = obj(value, `recentEvents[${i}]`);
      return {
        time: str(e, "time", `events[${i}]`),
        level: oneOf(e, "level", ["info", "warn", "error"] as const, `events[${i}]`),
        message: str(e, "message", `events[${i}]`),
      };
    }),
  };
}

export function decodeConfigResponse(payload: unknown): Config {
  return decodeConfig(checkResponse(payload)["config"]);
}

export function decodeActionResponse(payload: unknown): Status {
  return decodeStatus(obj(checkResponse(payload)["status"], "status"));
}

export function decodeError(payload: unknown, status: number | null): ApiError {
  let message = status === null ? "Memory Sentry error." : `HTTP ${status}`;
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
      root["contractVersion"] !== API_VERSION
    ) {
      return new ApiError("incompatible", message, code);
    }
  }
  return new ApiError("http", message, code);
}

export function scopeKey(role: Role, tag?: string): string {
  return tag ? `${role}:${tag}` : role;
}

/** A role/tag scope can hold distinct automatic defaults (an active audio
 * session raises one process to the audio floor): report them all, sorted,
 * instead of whichever process happens to be first. */
export function limitScope(
  scope: Target[],
  tag?: string,
): { pinned: number | null; inherited: number[] } {
  const first = scope[0]!;
  return {
    pinned: tag ? first.tagManualCapMB : first.roleManualCapMB,
    inherited: tag && first.roleManualCapMB !== null
      ? [first.roleManualCapMB]
      : [...new Set(scope.map((target) => target.defaultCapMB))].sort((a, b) => a - b),
  };
}
