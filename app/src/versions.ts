import { ISSUES_URL } from "./api";

// Versions for issue reports. Spotify comes from the host PlatformData
// when the client exposes it, else from the server reading the running
// Spotify.exe file version; Spicetify from Config. Anything missing or
// malformed is reported as unknown, never guessed.

declare const Spicetify:
  | {
      Config?: { version?: unknown };
      Platform?: { PlatformData?: { client_version_quadruple?: unknown } };
    }
  | undefined;

const VERSION = /^[0-9][0-9A-Za-z.+-]*$/;

function clean(value: unknown): string {
  return typeof value === "string" && value.length <= 64 && VERSION.test(value) ? value : "unknown";
}

function hostVersions(): { spotify: string; spicetify: string } {
  try {
    if (typeof Spicetify === "undefined") return { spotify: "unknown", spicetify: "unknown" };
    return {
      spotify: clean(Spicetify?.Platform?.PlatformData?.client_version_quadruple),
      spicetify: clean(Spicetify?.Config?.version),
    };
  } catch {
    return { spotify: "unknown", spicetify: "unknown" };
  }
}

export function versionsText(memorySentry: string, windows: string, spotifyServer: string, commit: string, architecture: string): string {
  const host = hostVersions();
  return [
    `Memory Sentry: ${clean(memorySentry)}${/^[0-9a-f]{40}$/i.test(commit) ? ` (${commit.slice(0, 7).toLowerCase()})` : ""}`,
    `Spotify: ${host.spotify !== "unknown" ? host.spotify : clean(spotifyServer)}`,
    `Windows: ${/^[A-Za-z0-9 ()]{1,64}$/.test(windows) ? windows : "unknown"}`,
    `Spicetify: ${host.spicetify}`,
    `Architecture: ${architecture === "x64" || architecture === "arm64" ? architecture : "unknown"}`,
  ].join("\n");
}

// Prefilled GitHub issue form. The user reviews and submits; nothing is
// created here. Returns null when the URL would be too long, so the caller
// can fall back to copying the text instead.
export function issueUrl(versions: string, details: string): string | null {
  const params = new URLSearchParams({
    template: "plugin-bug.yml",
    versions,
    logs: details,
  });
  const url = `${ISSUES_URL}/new?${params}`;
  return url.length <= 6000 ? url : null;
}
