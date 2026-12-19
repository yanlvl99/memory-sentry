import { fetchWithTimeout, REPO_URL } from "./api";

export interface UpdateInfo {
  version: string;
  // Build commit named by the release body marker, else its target
  // commit ("" when neither names a full hash).
  commit: string;
  architecture: string;
  notes: string[];
  url: string;
  downloadUrl: string;
  publishedAt: string;
}

// Dismissal is per build: a re-released version with a new commit shows
// again, while a commitless update keeps the plain version key.
export function updateKey(update: UpdateInfo): string {
  return update.commit ? `${update.version}@${update.commit}` : update.version;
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

// Only a full hash names a build; a branch name or anything shorter is
// unknown, so it can never read as a different build.
function commit(value: unknown): string {
  const raw = text(value).trim().toLowerCase();
  return /^[0-9a-f]{40}$/.test(raw) ? raw : "";
}

function sameVersion(a: string, b: string): boolean {
  const left = parseVersion(a);
  const right = parseVersion(b);
  return !!left && !!right &&
    left.core.every((part, i) => part === right.core[i]) &&
    left.pre.length === right.pre.length &&
    left.pre.every((part, i) => part === right.pre[i]);
}

// A newer version is an update as before. The same version is one only
// when both commits are known and differ (a re-release under the same
// tag); a lower version never is.
function isUpdate(
  version: string,
  currentVersion: string,
  releaseCommit: string,
  currentCommit: string,
): boolean {
  if (isNewerVersion(version, currentVersion)) return true;
  const release = commit(releaseCommit);
  const installed = commit(currentCommit);
  return release !== "" && installed !== "" && release !== installed &&
    sameVersion(version, currentVersion);
}

// Parsed, not prefix-matched: ../../ and %2e%2e normalize out of the repo path.
function repoUrl(value: string): string | null {
  try {
    const url = new URL(value);
    const repo = new URL(REPO_URL);
    return url.origin === repo.origin &&
      !url.username &&
      !url.password &&
      url.pathname.startsWith(`${repo.pathname}/`)
      ? url.href
      : null;
  } catch {
    return null;
  }
}

// The body marker is the build commit of record: re-releasing under an
// existing tag rewrites the body, but the tag's target commit stays at
// the first release. The target is only a fallback for releases with no
// marker; a present but malformed marker names no build.
function releaseCommitOf(release: Record<string, unknown>): string {
  const markers = [...text(release["body"]).matchAll(/<!--\s*memory-sentry-build:([^>]*)-->/g)];
  const marker = markers[markers.length - 1];
  return marker ? commit(marker[1]) : commit(release["target_commitish"]);
}

function noteLines(body: string): string[] {
  // The build marker is metadata, never a displayed note.
  body = body.replace(/<!--\s*memory-sentry-build:[^>]*-->/g, "");
  // New release bodies fold the pull-request list into a <details> block at
  // the end; the notes are the changelog bullets before it, not the intro.
  const folded = body.search(/^\s*<details\b/im);
  const visible = folded < 0 ? body : body.slice(0, folded);
  return visible
    .split(/\r?\n/)
    .filter((line) => folded < 0 || /^\s*[-*]\s+/.test(line))
    .map((line) =>
      line
        .replace(/^#{1,6}\s+/, "")
        .replace(/^\s*[-*]\s+/, "")
        .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
        .replace(/[*`]/g, "")
        .trim()
        .slice(0, 2000),
    )
    .filter((line) => line.length > 0 && !/^(full changelog|what changed|what's new)/i.test(line))
    .slice(0, 50);
}

function isPrerelease(version: string): boolean {
  return (parseVersion(version)?.pre.length ?? 0) > 0;
}

// Fresh and cached updates share one binding: the release page names this
// version, and the download is that page or the matching-architecture MSI
// under the same tag (the page when the architecture is unknown).
function boundUrls(version: string, architecture: string, url: string, downloadUrl: string): boolean {
  const tag = url === `${REPO_URL}/releases/tag/v${version}` ? `v${version}`
    : url === `${REPO_URL}/releases/tag/${version}` ? version : null;
  if (!tag) return false;
  if (downloadUrl === url) return true;
  if (architecture !== "x64" && architecture !== "arm64") return false;
  const prefix = `${REPO_URL}/releases/download/${tag}/`;
  const file = downloadUrl.startsWith(prefix) ? downloadUrl.slice(prefix.length) : "";
  return file.length > architecture.length + 5 &&
    file.endsWith(`-${architecture}.msi`) && !/[%/?#]/.test(file);
}

function validPublishedAt(value: string): boolean {
  return /^\d{4}-\d{2}-\d{2}T/.test(value) && Number.isFinite(Date.parse(value));
}

export function decodeRelease(
  payload: unknown,
  currentVersion: string,
  architecture: string,
  currentCommit: string,
): UpdateInfo | null {
  const release = record(payload);
  if (!release || release["draft"] === true) return null;
  const version = text(release["tag_name"]).replace(/^v/, "");
  const url = repoUrl(text(release["html_url"]));
  const publishedAt = text(release["published_at"]);
  if (!version || !url || !validPublishedAt(publishedAt)) return null;
  const releaseCommit = releaseCommitOf(release);
  if (!isUpdate(version, currentVersion, releaseCommit, currentCommit)) return null;
  if (!boundUrls(version, architecture, url, url)) return null;
  const assets = Array.isArray(release["assets"]) ? release["assets"] : [];
  // Matching architecture only; otherwise fall back to the release page.
  const msi = assets
    .map(record)
    .filter((asset): asset is Record<string, unknown> => asset !== null)
    .map((asset) => repoUrl(text(asset["browser_download_url"])))
    .find(
      (href): href is string =>
        href !== null && href !== url && boundUrls(version, architecture, url, href),
    );
  return {
    version,
    commit: releaseCommit,
    architecture,
    notes: noteLines(text(release["body"])),
    url,
    downloadUrl: msi ?? url,
    publishedAt,
  };
}

// Prereleases only count when the installed build is one.
export function decodeReleases(
  payload: unknown,
  currentVersion: string,
  architecture: string,
  currentCommit: string,
): UpdateInfo | null {
  if (!Array.isArray(payload)) return null;
  let best: UpdateInfo | null = null;
  for (const item of payload) {
    const release = record(item);
    if (!release || release["draft"] === true) continue;
    if (release["prerelease"] === true && !isPrerelease(currentVersion)) continue;
    const candidate = decodeRelease(release, currentVersion, architecture, currentCommit);
    if (candidate && (!best || isNewerVersion(candidate.version, best.version))) best = candidate;
  }
  return best;
}

/** A cached result is untrusted input: re-check version and URLs before use. */
export function validCachedUpdate(
  value: unknown,
  currentVersion: string,
  architecture: string,
  currentCommit: string,
): UpdateInfo | null {
  const update = record(value);
  if (!update) return null;
  const version = text(update["version"]);
  const url = repoUrl(text(update["url"]));
  const downloadUrl = repoUrl(text(update["downloadUrl"]));
  const releaseCommit = commit(update["commit"]);
  if (!version || !isUpdate(version, currentVersion, releaseCommit, currentCommit)) return null;
  if (text(update["architecture"]) !== architecture) return null;
  if (!url || !downloadUrl) return null;
  if (!boundUrls(version, architecture, url, downloadUrl)) return null;
  if (!validPublishedAt(text(update["publishedAt"]))) return null;
  if (!Array.isArray(update["notes"]) || !update["notes"].every((n) => typeof n === "string"))
    return null;
  return {
    version,
    commit: releaseCommit,
    architecture,
    notes: (update["notes"] as string[]).slice(0, 50).map((n) => n.slice(0, 2000)),
    url,
    downloadUrl,
    publishedAt: text(update["publishedAt"]),
  };
}

/** The stored cache envelope is untrusted too: a future or infinite
 * timestamp would otherwise read as fresh forever. */
export function decodeUpdateCache(
  value: unknown,
  installed: string,
  architecture: string,
  now: number,
  currentCommit: string,
): { update: UpdateInfo | null; fresh: boolean } | null {
  const cache = record(value);
  const at = cache?.["at"];
  if (!cache || cache["installed"] !== installed) return null;
  // Bound to the installed commit too: a cache from another build of the
  // same version (or an old cache with no commit, when this build has
  // one) must neither resurrect nor suppress a same-version update.
  if (commit(cache["commit"]) !== commit(currentCommit)) return null;
  if (typeof at !== "number" || !Number.isFinite(at) || at <= 0 || at > now) return null;
  const fresh = now - at < 86400000;
  if (!cache["update"]) return { update: null, fresh };
  const update = validCachedUpdate(cache["update"], installed, architecture, currentCommit);
  return update ? { update, fresh } : null;
}

async function fetchJson(url: string): Promise<unknown> {
  return fetchWithTimeout(url, {
    cache: "no-store",
    credentials: "omit",
    headers: { Accept: "application/vnd.github+json" },
  }, (response) => {
    if (!response.ok) throw new Error(`GitHub ${response.status}`);
    return response.json();
  });
}

export async function fetchLatestUpdate(
  currentVersion: string,
  architecture: string,
  currentCommit: string,
): Promise<UpdateInfo | null> {
  // /releases/latest never returns a prerelease.
  if (isPrerelease(currentVersion)) {
    try {
      return decodeReleases(
        await fetchJson(`${RELEASES}?per_page=20`),
        currentVersion,
        architecture,
        currentCommit,
      );
    } catch {
    }
  }
  return decodeRelease(await fetchJson(LATEST_RELEASE), currentVersion, architecture, currentCommit);
}
