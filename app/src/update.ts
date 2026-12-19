// Update check against the project's own GitHub Releases. The local API
// contract is untouched; this only reads the public release feed, fails
// silently offline, and never downloads or installs anything by itself.

export interface UpdateInfo {
  version: string;
  architecture: string;
  name: string;
  notes: string[];
  url: string;
  downloadUrl: string;
  publishedAt: string;
}

const RELEASES = "https://api.github.com/repos/yanlvl99/memory-sentry/releases";
const LATEST_RELEASE = `${RELEASES}/latest`;
const REPO_PREFIX = "https://github.com/yanlvl99/memory-sentry/";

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

/** Semver order, prereleases included: 1.0.0-rc.12 < 1.0.0-rc.13 < 1.0.0. */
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

/** Release notes as plain lines: headings, bullets and links flattened. */
function noteLines(body: string): string[] {
  return body
    .split(/\r?\n/)
    .map((line) =>
      line
        .replace(/^#{1,6}\s+/, "")
        .replace(/^[-*]\s+/, "")
        .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
        .replace(/[*_`]/g, "")
        .trim(),
    )
    .filter((line) => line.length > 0 && !/^(full changelog|what changed|what's new)/i.test(line))
    .slice(0, 6);
}

export function isPrerelease(version: string): boolean {
  return (parseVersion(version)?.pre.length ?? 0) > 0;
}

/** Decode a GitHub release payload; null when it is not a newer release. */
export function decodeRelease(
  payload: unknown,
  currentVersion: string,
  architecture = "x64",
): UpdateInfo | null {
  const release = record(payload);
  if (!release || release["draft"] === true) return null;
  const version = text(release["tag_name"]).replace(/^v/, "");
  const url = text(release["html_url"]);
  if (!version || !url.startsWith(REPO_PREFIX)) return null;
  if (!isNewerVersion(version, currentVersion)) return null;
  const assets = Array.isArray(release["assets"]) ? release["assets"] : [];
  // Only the matching architecture; a wrong-arch MSI is worse than the
  // release page, where the user can pick deliberately.
  const msi = assets
    .map(record)
    .filter((asset): asset is Record<string, unknown> => asset !== null)
    .map((asset) => text(asset["browser_download_url"]))
    .find(
      (href) =>
        href.startsWith(REPO_PREFIX) &&
        href.toLowerCase().endsWith(`-${architecture.toLowerCase()}.msi`),
    );
  return {
    version,
    architecture,
    name: text(release["name"]) || version,
    notes: noteLines(text(release["body"])),
    url,
    downloadUrl: msi ?? url,
    publishedAt: text(release["published_at"]),
  };
}

/** Newest applicable release from a /releases list. Prereleases only count
 * when the installed build is itself a prerelease. */
export function decodeReleases(
  payload: unknown,
  currentVersion: string,
  architecture = "x64",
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
  architecture = "x64",
): Promise<UpdateInfo | null> {
  // /releases/latest never returns a prerelease, so a prerelease install
  // would never see the next release candidate from it.
  if (isPrerelease(currentVersion)) {
    try {
      return decodeReleases(
        await fetchJson(`${RELEASES}?per_page=20`),
        currentVersion,
        architecture,
      );
    } catch {
      // Fall through to the stable feed before giving up.
    }
  }
  return decodeRelease(await fetchJson(LATEST_RELEASE), currentVersion, architecture);
}
