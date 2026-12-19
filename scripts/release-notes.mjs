import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

export function changelogSection(changelog, version) {
  const heading = new RegExp(`^## ${version.replaceAll(".", "\\.")}(?:\\s.*)?$`, "m");
  const start = changelog.search(heading);
  if (start < 0) throw new Error(`CHANGELOG.md has no section for ${version}.`);
  const rest = changelog.slice(start).replace(/^## .*\n/, "");
  const end = rest.search(/^## /m);
  const section = (end < 0 ? rest : rest.slice(0, end)).trim();
  if (!section) throw new Error(`CHANGELOG.md section for ${version} is empty.`);
  return section;
}

export function pullRequestNumbers(subjects) {
  const numbers = new Set();
  for (const subject of subjects) {
    const match =
      /^Merge pull request #(\d+)\b/.exec(subject) ?? /\(#(\d+)\)\s*$/.exec(subject);
    if (match) numbers.add(Number(match[1]));
  }
  return [...numbers].sort((a, b) => a - b);
}

function escapeTitle(title) {
  return title.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;")
    .replaceAll("[", "\\[").replaceAll("]", "\\]");
}

export function renderReleaseNotes(version, changelog, pullRequests) {
  const prerelease = version.includes("-") || version.startsWith("0.");
  const intro = prerelease
    ? "**Release candidate.** Do not treat this build as stable until the complete real-desktop Windows 10/11 audio, recovery, upgrade/uninstall, and restore-latency test matrix has passed. The official per-user MSI from GitHub Releases is the sole supported installation method."
    : "**Release.** Stable build. The complete real-desktop Windows 10/11 audio, recovery, upgrade/uninstall, and restore-latency test matrix should be reviewed before production use. The official per-user MSI from GitHub Releases is the sole supported installation method.";
  const prs = pullRequests.length
    ? pullRequests.map((pr) => `- [#${pr.number}](${pr.url}) — ${escapeTitle(pr.title)}`).join("\n")
    : "- No pull requests.";
  return `${intro}\n\n## What's changed\n\n${changelogSection(changelog, version)}\n\n<details>\n<summary><b>Pull requests</b></summary>\n\n${prs}\n\n</details>\n`;
}

function run(command, args) {
  return execFileSync(command, args, { encoding: "utf8" }).trim();
}

function main() {
  const version = process.argv[2];
  if (!version) throw new Error("Usage: node scripts/release-notes.mjs <version>");
  const previous = run("git", ["tag", "--merged", "HEAD", "--sort=-v:refname"])
    .split("\n")
    .find((tag) => /^v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(tag) && tag !== `v${version}`);
  const range = previous ? `${previous}..HEAD` : "HEAD";
  const subjects = run("git", ["log", "--format=%s", range]).split("\n");
  const pullRequests = pullRequestNumbers(subjects).map((number) =>
    JSON.parse(run("gh", ["pr", "view", String(number), "--json", "number,title,url"])),
  );
  process.stdout.write(
    renderReleaseNotes(version, readFileSync("CHANGELOG.md", "utf8"), pullRequests),
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
