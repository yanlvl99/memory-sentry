import {
  ApiError,
  checkResponse,
  decodeActionResponse,
  decodeConfigResponse,
  decodeError,
  decodeStatus,
  type Config,
  type Role,
  type Status,
} from "./contract";

const API = "http://127.0.0.1:38472";
export const REPO_URL = "https://github.com/yanlvl99/memory-sentry";
export const ISSUES_URL = `${REPO_URL}/issues`;
export const RELEASES_URL = `${REPO_URL}/releases`;
export const INSTALL_GUIDE_URL = `${REPO_URL}/blob/main/docs/INSTALLATION.md`;

// Injected by the installer into the built bundle; see build.mjs.
declare const MSS_TOKEN: string;

export function tokenInstalled(): boolean {
  return typeof MSS_TOKEN === "string" && !MSS_TOKEN.startsWith("__MSS");
}

// The timer stays armed while `read` consumes the body: headers arriving
// fast must not let a stalled body hang past the timeout.
export async function fetchWithTimeout<T>(
  url: string,
  init: RequestInit,
  read: (response: Response) => Promise<T>,
): Promise<T> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 5000);
  try {
    return await read(await fetch(url, { ...init, signal: controller.signal }));
  } finally {
    clearTimeout(timer);
  }
}

async function request(path: string, body?: unknown): Promise<unknown> {
  try {
    return await fetchWithTimeout(`${API}${path}`, {
      method: body === undefined ? "GET" : "POST",
      cache: "no-store",
      mode: "cors",
      credentials: "omit",
      headers: {
        Authorization: `Bearer ${MSS_TOKEN}`,
        ...(body === undefined ? {} : { "Content-Type": "application/json" }),
      },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    }, async (response) => {
      let payload: unknown = null;
      try {
        payload = await response.json();
      } catch (err) {
        // A malformed body is a null payload; an abort is a network error.
        if (!(err instanceof SyntaxError)) throw err;
      }
      if (!response.ok) throw decodeError(payload, response.status);
      return payload;
    });
  } catch (err) {
    if (err instanceof ApiError) throw err;
    throw new ApiError("network", err instanceof Error ? err.message : String(err));
  }
}

export async function fetchStatus(): Promise<Status> {
  return decodeStatus(await request("/api/status"));
}

export async function saveConfig(config: Config): Promise<Config> {
  // The policy range is server-owned output, not an input; send only settings.
  const { policy: _policy, ...settings } = config;
  return decodeConfigResponse(await request("/api/config", settings));
}

async function action(body: Record<string, unknown>): Promise<Status> {
  return decodeActionResponse(await request("/api/action", body));
}

export function setManualCap(role: Role, capMB: number, tag?: string): Promise<Status> {
  return action({ action: "setManualCap", role, capMB, tag });
}

export function clearManualCap(role: Role, tag?: string): Promise<Status> {
  return action({ action: "clearManualCap", role, tag });
}

export function releaseProcess(pid: number, creation: string): Promise<Status> {
  return action({ action: "trimProcess", pid, creation });
}

export function releaseType(role: Role): Promise<Status> {
  return action({ action: "trimRole", role });
}

export async function sendWindowState(focused: boolean, visible: boolean): Promise<void> {
  checkResponse(await request("/api/window-state", { focused, visible }));
}
