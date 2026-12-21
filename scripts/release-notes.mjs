import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

export function changelogSection(changelog, version) {
  changelog = changelog.replaceAll("\r\n", "\n");
  const escaped = version.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const heading = new RegExp(`^## ${escaped}(?:\\s.*)?$`, "m");
  const start = changelog.search(heading);
  if (start < 0) throw new Error(`CHANGELOG.md has no section for ${version}.`);
  const rest = changelog.slice(start).replace(/^## .*\n/, "");
  const end = rest.search(/^## /m);
  const section = (end < 0 ? rest : rest.slice(0, end)).trim();
  // The update screen reads these bullets; anything else would silently vanish there.
  if (!section || section.split("\n").some((line) => line.trim() && !line.startsWith("- ")))
    throw new Error(`CHANGELOG.md section for ${version} must be one "- " bullet per change.`);
  return section;
}

export function pullRequestNumbers(subjects) {
  const numbers = new Set();
  for (const subject of subjects) {
    const match = /^Merge pull request #(\d+)\b/.exec(subject);
    if (match) numbers.add(Number(match[1]));
  }
  return [...numbers].sort((a, b) => a - b);
}

function parseVersion(raw) {
  const match = /^v?(\d+)\.(\d+)\.(\d+)(?:-rc\.(\d+))?$/.exec(raw);
  return match && {
    core: match.slice(1, 4).map(Number),
    rc: match[4] === undefined ? Infinity : Number(match[4]),
  };
}

// git's v:refname sort puts 1.0.0-rc.12 above 1.0.0; semver does the opposite.
export function previousTag(tags, version) {
  const current = parseVersion(version);
  const below = tags
    .map((tag) => ({ tag, parsed: parseVersion(tag) }))
    .filter(({ parsed }) => parsed && compare(parsed, current) < 0)
    .sort((a, b) => compare(b.parsed, a.parsed));
  return below[0]?.tag;
}

function compare(a, b) {
  for (let i = 0; i < 3; i += 1) if (a.core[i] !== b.core[i]) return a.core[i] - b.core[i];
  return a.rc === b.rc ? 0 : a.rc - b.rc;
}

function escapeTitle(title) {
  return title.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;")
    .replaceAll("[", "\\[").replaceAll("]", "\\]");
}

export function renderReleaseNotes(version, changelog, pullRequests, buildCommit = "") {
  const prerelease = version.includes("-") || version.startsWith("0.");
  const intro = prerelease
    ? "**Release candidate.** Still in testing, not stable yet. Feedback from real use is welcome. Install with the official per-user MSI matching your PC (x64 or arm64) from GitHub Releases."
    : "**Release.** Install with the official per-user MSI matching your PC (x64 or arm64) from GitHub Releases.";
  const prs = pullRequests.length
    ? pullRequests.map((pr) => `- [#${pr.number}](${pr.url}) — ${escapeTitle(pr.title)} by @${pr.author}`).join("\n")
    : "- No pull requests.";
  // The dashboard reads this marker to tell two builds of one version
  // apart: re-releasing under an existing tag rewrites the body, but not
  // the tag or its target commit. No valid commit, no marker.
  const marker = /^[0-9a-f]{40}$/i.test(buildCommit)
    ? `\n<!-- memory-sentry-build: ${buildCommit.toLowerCase()} -->\n`
    : "";
  const signing = `## Code signing policy\n\nCode signing is not set up yet, and current downloads are unsigned. Once the project is approved:\n\nFree code signing provided by SignPath.io, certificate by SignPath Foundation.\n\n- Authors: [yanlvl99](https://github.com/yanlvl99)\n- Reviewers: [yanlvl99](https://github.com/yanlvl99)\n- Approvers: [yanlvl99](https://github.com/yanlvl99)\n- Privacy policy: [PRIVACY.md](https://github.com/yanlvl99/memory-sentry/blob/main/PRIVACY.md) — Memory Sentry collects no usage data.\n\nOnly release builds made from this repository's source code will be submitted for signing, and each release is approved manually. Downloads published before signing is set up may still be unsigned.`;
  return `${intro}\n\n## What's changed\n\n${changelogSection(changelog, version)}\n\n${signing}\n\n<details>\n<summary><b>Pull requests</b></summary>\n\n${prs}\n\n</details>\n${marker}`;
}

function run(command, args) {
  return execFileSync(command, args, { encoding: "utf8" }).trim();
}

function main() {
  const version = process.argv[2];
  if (!version) throw new Error("Usage: node scripts/release-notes.mjs <version>");
  const previous = previousTag(run("git", ["tag", "--merged", "HEAD"]).split("\n"), version);
  if (!previous) throw new Error(`No release tag below ${version} is reachable from HEAD.`);
  const subjects = run("git", ["log", "--format=%s", `${previous}..HEAD`]).split("\n");
  const pullRequests = pullRequestNumbers(subjects).map((number) => {
    const pr = JSON.parse(
      run("gh", ["pr", "view", String(number), "--json", "number,title,url,author"]),
    );
    if (!pr.author?.login) throw new Error(`Pull request #${number} has no author.`);
    return { ...pr, author: pr.author.login };
  });
  process.stdout.write(
    renderReleaseNotes(
      version,
      readFileSync("CHANGELOG.md", "utf8"),
      pullRequests,
      process.env.GITHUB_SHA ?? "",
    ),
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
