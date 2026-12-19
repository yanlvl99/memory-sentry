// Loopback API client. Endpoints and payloads are unchanged from the JS app;
// only decoding and error typing are new.

import {
  ApiError,
  checkContract,
  decodeActionResponse,
  decodeConfigResponse,
  decodeError,
  decodeStatus,
  type Config,
  type Role,
  type Status,
} from "./contract";

const API = "http://127.0.0.1:38472";
const GITHUB_URL = "https://github.com/yanlvl99/memory-sentry";
export const ISSUES_URL = `${GITHUB_URL}/issues`;
export const RELEASES_URL = `${GITHUB_URL}/releases`;
export const INSTALL_GUIDE_URL = `${GITHUB_URL}/blob/main/docs/INSTALLATION.md`;

// Injected by the installer into the built bundle; see build.mjs.
declare const MSS_TOKEN: string;

export function tokenInstalled(): boolean {
  return typeof MSS_TOKEN === "string" && !MSS_TOKEN.startsWith("__MSS");
}

async function request(path: string, body?: unknown): Promise<unknown> {
  let response: Response;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 5000);
  try {
    response = await fetch(`${API}${path}`, {
      signal: controller.signal,
      method: body === undefined ? "GET" : "POST",
      cache: "no-store",
      mode: "cors",
      credentials: "omit",
      headers: {
        Authorization: `Bearer ${MSS_TOKEN}`,
        ...(body === undefined ? {} : { "Content-Type": "application/json" }),
      },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    });
  } catch (err) {
    throw new ApiError("network", err instanceof Error ? err.message : String(err));
  } finally {
    clearTimeout(timer);
  }
  let payload: unknown = null;
  try {
    payload = await response.json();
  } catch {
    payload = null;
  }
  if (!response.ok) throw decodeError(payload, response.status);
  return payload;
}

export async function fetchStatus(): Promise<Status> {
  return decodeStatus(await request("/api/status"));
}

export async function saveConfig(config: Config): Promise<Config> {
  // The policy range is server-owned output, not an input; send only settings.
  const { policy: _policy, ...settings } = config;
  return decodeConfigResponse(await request("/api/config", settings));
}

export async function setManualCap(role: Role, capMB: number, tag?: string): Promise<Status> {
  return decodeActionResponse(
    await request("/api/action", { action: "setManualCap", role, capMB, ...(tag ? { tag } : {}) }),
  );
}

export async function clearManualCap(role: Role, tag?: string): Promise<Status> {
  return decodeActionResponse(
    await request("/api/action", { action: "clearManualCap", role, ...(tag ? { tag } : {}) }),
  );
}

/** Manual trim frees resident pages only; it never applies a cap. */
export async function trimProcess(pid: number, creation: string): Promise<Status> {
  return decodeActionResponse(await request("/api/action", { action: "trimProcess", pid, creation }));
}

export async function trimRole(role: Role): Promise<Status> {
  return decodeActionResponse(await request("/api/action", { action: "trimRole", role }));
}

export async function sendWindowState(focused: boolean, visible: boolean): Promise<void> {
  checkContract(await request("/api/window-state", { focused, visible }));
}
