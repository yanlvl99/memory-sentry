import { REPO_URL } from "./api";

export interface UpdateInfo {
  version: string;
  architecture: string;
  notes: string[];
  url: string;
  downloadUrl: string;
  publishedAt: string;
}

const RELEASES = `https://api.github.com/repos/${REPO_URL.split("github.com/")[1]}/releases`;
const LATEST_RELEASE = `${RELEASES}/latest`;

interface Version {
  core: [number, number, number];
  pre: (number | string)[];
}

function parseVersion(raw: string): Version | null {
  const match = /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/.exec(raw.trim());
  if (!match) return null;
  return {
    core: [Number(match[1]), Number(match[2]), Number(match[3])],
    pre: match[4]
      ? match[4].split(".").map((part) => (/^\d+$/.test(part) ? Number(part) : part))
      : [],
  };
}

export function isNewerVersion(candidate: string, current: string): boolean {
  const next = parseVersion(candidate);
  const installed = parseVersion(current);
  if (!next || !installed) return false;
  for (let i = 0; i < 3; i += 1) {
    if (next.core[i] !== installed.core[i]) return (next.core[i] ?? 0) > (installed.core[i] ?? 0);
  }
  if (next.pre.length === 0) return installed.pre.length > 0;
  if (installed.pre.length === 0) return false;
  for (let i = 0; i < Math.max(next.pre.length, installed.pre.length); i += 1) {
    const a = next.pre[i];
    const b = installed.pre[i];
    if (a === undefined) return false;
    if (b === undefined) return true;
    if (a === b) continue;
    if (typeof a === "number" && typeof b === "number") return a > b;
    if (typeof a === "number") return false;
    if (typeof b === "number") return true;
    return a > b;
  }
  return false;
}

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}
function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

// Parsed, not prefix-matched: ../../ and %2e%2e normalize out of the repo path.
function repoUrl(value: string): string | null {
  try {
    const url = new URL(value);
    const repo = new URL(REPO_URL);
    return url.origin === repo.origin && url.pathname.startsWith(`${repo.pathname}/`)
      ? url.href
      : null;
  } catch {
    return null;
  }
}

function noteLines(body: string): string[] {
  return body
    .split(/\r?\n/)
    .map((line) =>
      line
        .replace(/^#{1,6}\s+/, "")
        .replace(/^[-*]\s+/, "")
        .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
        .replace(/[*`]/g, "")
        .trim()
        .slice(0, 500),
    )
    .filter((line) => line.length > 0 && !/^(full changelog|what changed|what's new)/i.test(line))
    .slice(0, 50);
}

function isPrerelease(version: string): boolean {
  return (parseVersion(version)?.pre.length ?? 0) > 0;
}

export function decodeRelease(
  payload: unknown,
  currentVersion: string,
  architecture: string,
): UpdateInfo | null {
  const release = record(payload);
  if (!release || release["draft"] === true) return null;
  const version = text(release["tag_name"]).replace(/^v/, "");
  const url = repoUrl(text(release["html_url"]));
  if (!version || !url) return null;
  if (!isNewerVersion(version, currentVersion)) return null;
  const assets = Array.isArray(release["assets"]) ? release["assets"] : [];
  // Matching architecture only; otherwise fall back to the release page.
  const msi = assets
    .map(record)
    .filter((asset): asset is Record<string, unknown> => asset !== null)
    .map((asset) => repoUrl(text(asset["browser_download_url"])))
    .find(
      (href): href is string =>
        href !== null && href.toLowerCase().endsWith(`-${architecture.toLowerCase()}.msi`),
    );
  return {
    version,
    architecture,
    notes: noteLines(text(release["body"])),
    url,
    downloadUrl: msi ?? url,
    publishedAt: text(release["published_at"]),
  };
}

// Prereleases only count when the installed build is one.
export function decodeReleases(
  payload: unknown,
  currentVersion: string,
  architecture: string,
): UpdateInfo | null {
  if (!Array.isArray(payload)) return null;
  let best: UpdateInfo | null = null;
  for (const item of payload) {
    const release = record(item);
    if (!release || release["draft"] === true) continue;
    if (release["prerelease"] === true && !isPrerelease(currentVersion)) continue;
    const candidate = decodeRelease(release, currentVersion, architecture);
    if (candidate && (!best || isNewerVersion(candidate.version, best.version))) best = candidate;
  }
  return best;
}

/** A cached result is untrusted input: re-check version and URLs before use. */
export function validCachedUpdate(value: unknown, currentVersion: string): UpdateInfo | null {
  const update = record(value);
  if (!update) return null;
  const version = text(update["version"]);
  const url = repoUrl(text(update["url"]));
  const downloadUrl = repoUrl(text(update["downloadUrl"]));
  const architecture = text(update["architecture"]);
  if (!version || !isNewerVersion(version, currentVersion)) return null;
  if (architecture !== "x64" && architecture !== "arm64") return null;
  if (!url || !downloadUrl) return null;
  if (!Array.isArray(update["notes"]) || !update["notes"].every((n) => typeof n === "string"))
    return null;
  return {
    version,
    architecture,
    notes: (update["notes"] as string[]).slice(0, 50).map((n) => n.slice(0, 500)),
    url,
    downloadUrl,
    publishedAt: text(update["publishedAt"]),
  };
}

async function fetchJson(url: string): Promise<unknown> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 5000);
  try {
    const response = await fetch(url, {
      cache: "no-store",
      credentials: "omit",
      headers: { Accept: "application/vnd.github+json" },
      signal: controller.signal,
    });
    if (!response.ok) throw new Error(`GitHub responded ${response.status}.`);
    return await response.json();
  } finally {
    clearTimeout(timer);
  }
}

export async function fetchLatestUpdate(
  currentVersion: string,
  architecture: string,
): Promise<UpdateInfo | null> {
  // /releases/latest never returns a prerelease.
  if (isPrerelease(currentVersion)) {
    try {
      return decodeReleases(
        await fetchJson(`${RELEASES}?per_page=20`),
        currentVersion,
        architecture,
      );
    } catch {
    }
  }
  return decodeRelease(await fetchJson(LATEST_RELEASE), currentVersion, architecture);
}
