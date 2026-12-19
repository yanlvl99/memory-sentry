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
export type Architecture = "x64" | "arm64";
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
  roleManualCapMB: number | null;
  tagManualCapMB: number | null;
  defaultCapMB: number;
}

export interface Status {
  /** Older v1 server: no per-tag limits or trim; tag editors stay disabled. */
  legacyServer: boolean;
  helper: { version: string; startedAt: string; architecture: Architecture };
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
function numIn(value: unknown, path: string, min: number, max: number): number {
  const n = num(value, path);
  if (n < min || n > max) fail(path);
  return n;
}
function intIn(value: unknown, path: string, min: number, max: number): number {
  const n = numIn(value, path, min, max);
  if (!Number.isInteger(n)) fail(path);
  return n;
}
function numOrNullIn(value: unknown, path: string, min: number, max: number): number | null {
  return value === null ? null : numIn(value, path, min, max);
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
  // An enum this build cannot render means the other side moved on.
  if (!(allowed as readonly string[]).includes(text))
    throw new ApiError("incompatible", `Unknown value at ${path}: ${text}.`);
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
  if (root["ok"] === false) throw decodeError(root, null);
  if (root["ok"] !== true) fail("$.ok");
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
  const minMB = intIn(policy["minMB"], `${path}.policy.minMB`, 1, 65536);
  const config: Config = {
    enabled: bool(c["enabled"], `${path}.enabled`),
    // Server clamps (Runtime.rs): delay 0.5-60 s, refresh 250-10000 ms.
    hiddenDelaySeconds: numIn(c["hiddenDelaySeconds"], `${path}.hiddenDelaySeconds`, 0.5, 60),
    refreshIntervalMs: intIn(c["refreshIntervalMs"], `${path}.refreshIntervalMs`, 250, 10000),
    optimizeWhenBackground: bool(c["optimizeWhenBackground"], `${path}.optimizeWhenBackground`),
    optimizeWhenMinimized: bool(c["optimizeWhenMinimized"], `${path}.optimizeWhenMinimized`),
    optimizeWhenHidden: bool(c["optimizeWhenHidden"], `${path}.optimizeWhenHidden`),
    policy: { minMB, maxMB: intIn(policy["maxMB"], `${path}.policy.maxMB`, minMB, 65536) },
  };
  if (!config.optimizeWhenBackground && !config.optimizeWhenMinimized && !config.optimizeWhenHidden)
    fail(path);
  return config;
}

function capOrNull(value: unknown, path: string, policy: Config["policy"]): number | null {
  return value === null ? null : intIn(value, path, policy.minMB, policy.maxMB);
}

/** Legacy shape is both fields absent; a partial new shape fails closed. */
function manualCaps(t: Obj, path: string, policy: Config["policy"]): Pick<Target, "roleManualCapMB" | "tagManualCapMB"> {
  if (t["roleManualCapMB"] === undefined && t["tagManualCapMB"] === undefined) {
    // Older v1 servers send only manualCapMB, which meant the role cap.
    return { roleManualCapMB: capOrNull(t["manualCapMB"], `${path}.manualCapMB`, policy), tagManualCapMB: null };
  }
  if (t["roleManualCapMB"] === undefined || t["tagManualCapMB"] === undefined) fail(path);
  const roleManualCapMB = capOrNull(t["roleManualCapMB"], `${path}.roleManualCapMB`, policy);
  if (t["manualCapMB"] !== undefined
      && capOrNull(t["manualCapMB"], `${path}.manualCapMB`, policy) !== roleManualCapMB) fail(path);
  return {
    roleManualCapMB,
    tagManualCapMB: capOrNull(t["tagManualCapMB"], `${path}.tagManualCapMB`, policy),
  };
}

function decodeTarget(value: unknown, path: string, policy: Config["policy"]): Target {
  const t = obj(value, path);
  return {
    pid: intIn(t["pid"], `${path}.pid`, 1, 4294967295),
    creation: str(t["creation"], `${path}.creation`),
    role: oneOf(t["role"], ROLES, `${path}.role`),
    subLabel: strOrNull(t["subLabel"], `${path}.subLabel`),
    workingSetMB: numOrNullIn(t["workingSetMB"], `${path}.workingSetMB`, 0, 1048576),
    privateWorkingSetMB: numOrNullIn(t["privateWorkingSetMB"], `${path}.privateWorkingSetMB`, 0, 1048576),
    cpuPercent: numOrNullIn(t["cpuPercent"], `${path}.cpuPercent`, 0, 100),
    pageFaultsDelta: numOrNullIn(t["pageFaultsDelta"], `${path}.pageFaultsDelta`, 0, Number.MAX_SAFE_INTEGER),
    pageFaultsPerSec: numOrNullIn(t["pageFaultsPerSec"], `${path}.pageFaultsPerSec`, 0, Number.MAX_SAFE_INTEGER),
    capped: bool(t["capped"], `${path}.capped`),
    manual: bool(t["manual"], `${path}.manual`),
    limitMB: t["limitMB"] === null ? null : intIn(t["limitMB"], `${path}.limitMB`, 1, policy.maxMB),
    ...manualCaps(t, path, policy),
    defaultCapMB: intIn(t["defaultCapMB"], `${path}.defaultCapMB`, 1, policy.maxMB),
  };
}

export function decodeStatus(payload: unknown): Status {
  const root = checkContract(payload);
  const helper = obj(root["helper"], "helper");
  const spotify = obj(root["spotify"], "spotify");
  const memory = obj(root["memory"], "memory");
  const telemetry = obj(root["telemetry"], "telemetry");
  const config = decodeConfig(root["config"]);
  const version = str(helper["version"], "version");
  if (!version) fail("version");
  const lastAction =
    root["lastAction"] === null
      ? null
      : (() => {
          const a = obj(root["lastAction"], "lastAction");
          return {
            time: str(a["time"], "time"),
            applied: intIn(a["applied"], "applied", 0, 100000),
            failures: arr(a["failures"], "failures").map((f, i) =>
              str(f, `lastAction.failures[${i}]`),
            ),
          };
        })();
  const rawTargets = arr(memory["targets"], "targets");
  return {
    legacyServer: rawTargets.length === 0 || rawTargets.some(
      (t) => typeof t === "object" && t !== null && !("roleManualCapMB" in (t as Obj)),
    ),
    helper: {
      version,
      startedAt: str(helper["startedAt"], "startedAt"),
      architecture: oneOf(helper["architecture"], ["x64", "arm64"] as const, "architecture"),
    },
    spotify: {
      rootPid: spotify["rootPid"] === null ? null : intIn(spotify["rootPid"], "rootPid", 1, 4294967295),
      windowState: oneOf(spotify["windowState"], WINDOW_STATES, "windowState"),
      windowStateReason: str(spotify["windowStateReason"], "windowStateReason"),
      hiddenSeconds: numIn(spotify["hiddenSeconds"], "hiddenSeconds", 0, Number.MAX_SAFE_INTEGER),
      clientForeground: bool(spotify["clientForeground"], "clientForeground"),
      clientStateAgeSeconds: numOrNullIn(
        spotify["clientStateAgeSeconds"],
        "clientStateAgeSeconds",
        0,
        Number.MAX_SAFE_INTEGER,
      ),
    },
    config,
    memory: {
      privateWorkingSet: bool(memory["privateWorkingSet"], "privateWorkingSet"),
      systemTotalMB: numIn(memory["systemTotalMB"], "systemTotalMB", 0, 1048576),
      systemAvailableMB: numIn(memory["systemAvailableMB"], "systemAvailableMB", 0, 1048576),
      pressureLevel: oneOf(
        memory["pressureLevel"],
        ["scarce", "normal", "plentiful"] as const,
        "pressureLevel",
      ),
      targets: rawTargets.map((t, i) =>
        decodeTarget(t, `memory.targets[${i}]`, config.policy),
      ),
    },
    lastAction,
    telemetry: {
      lastRestoreDurationMs: numOrNullIn(
        telemetry["lastRestoreDurationMs"],
        "lastRestoreDurationMs",
        0,
        Number.MAX_SAFE_INTEGER,
      ),
      lastRestoreAt: strOrNull(telemetry["lastRestoreAt"], "lastRestoreAt"),
      lastRestoreRestored: intIn(telemetry["lastRestoreRestored"], "lastRestoreRestored", 0, 100000),
      lastRestoreFailures: intIn(telemetry["lastRestoreFailures"], "lastRestoreFailures", 0, 100000),
      pageFaultDelta: numOrNullIn(telemetry["pageFaultDelta"], "pageFaultDelta", 0, Number.MAX_SAFE_INTEGER),
      pageFaultsPerSecond: numOrNullIn(
        telemetry["pageFaultsPerSecond"],
        "pageFaultsPerSecond",
        0,
        Number.MAX_SAFE_INTEGER,
      ),
      sampleIntervalMs: numOrNullIn(telemetry["sampleIntervalMs"], "sampleIntervalMs", 0, Number.MAX_SAFE_INTEGER),
    },
    lastError: str(root["lastError"], "lastError"),
    recentEvents: arr(root["recentEvents"], "recentEvents").map((value, i) => {
      const e = obj(value, `recentEvents[${i}]`);
      return {
        time: str(e["time"], `events[${i}].time`),
        level: oneOf(e["level"], ["info", "warn", "error"] as const, `events[${i}].level`),
        message: str(e["message"], `events[${i}].message`),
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
export function decodeError(payload: unknown, status: number | null): ApiError {
  let message = status === null ? "Server error." : `HTTP ${status}`;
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

/** Tag cap wins over role cap; neither means automatic. */
export function effectiveCapMB(target: Target): number | null {
  return target.tagManualCapMB ?? target.roleManualCapMB;
}

export function scopeKey(role: Role, tag?: string): string {
  return tag ? `${role}:${tag}` : role;
}
