import assert from "node:assert/strict";
import test from "node:test";
import {
  changelogSection,
  previousTag,
  pullRequestNumbers,
  renderReleaseNotes,
} from "./release-notes.mjs";

const changelog = `# Changelog

## 1.0.0-rc.12

- First change.
- Second change.

## 1.0.0-rc.11 — Older

- Old change.
`;

test("changelog section stops at the next version", () => {
  assert.equal(changelogSection(changelog, "1.0.0-rc.12"), "- First change.\n- Second change.");
  assert.equal(
    changelogSection(changelog.replaceAll("\n", "\r\n"), "1.0.0-rc.12"),
    "- First change.\n- Second change.",
  );
  assert.throws(() => changelogSection(changelog, "1.0.0-rc.13"), /no section/);
  assert.throws(
    () => changelogSection("## 1.0.0\n\nA paragraph.\n", "1.0.0"),
    /one "- " bullet/,
  );
});

test("pull requests come from merge subjects, once, in order", () => {
  assert.deepEqual(
    pullRequestNumbers([
      "Merge pull request #134 from yanlvl99/feat/msi-icon",
      "Merge pull request #133 from yanlvl99/feat/app-icon-mark",
      "Merge pull request #134 from yanlvl99/feat/msi-icon",
      "fix: reference an issue (#118)",
    ]),
    [133, 134],
  );
});

test("previous tag follows semver, stable above its release candidates", () => {
  const tags = ["v1.0.0-rc.10", "v1.0.0", "v1.0.0-rc.12", "v0.3.4", "nightly-2026-01-01"];
  assert.equal(previousTag(tags, "1.0.1"), "v1.0.0");
  assert.equal(previousTag(tags, "1.0.0"), "v1.0.0-rc.12");
  assert.equal(previousTag(tags, "1.0.0-rc.12"), "v1.0.0-rc.10");
  assert.equal(previousTag(tags, "0.3.4"), undefined);
  assert.equal(previousTag(["v1.0.0-2", "v1.0.0-1a"], "1.0.0"), "v1.0.0-1a");
});

test("release body is the changelog with pull requests folded at the end", () => {
  const body = renderReleaseNotes("1.0.0-rc.12", changelog, [
    { number: 134, title: "Brand the [MSI] <installer>", url: "https://github.com/yanlvl99/memory-sentry/pull/134" },
  ]);
  assert.match(body, /^\*\*Release candidate\.\*\*/);
  assert.match(body, /## What's changed\n\n- First change\.\n- Second change\./);
  assert.match(
    body,
    /<details>\n<summary><b>Pull requests<\/b><\/summary>\n\n- \[#134\]\(https:\/\/github\.com\/yanlvl99\/memory-sentry\/pull\/134\) — Brand the \\\[MSI\\\] &lt;installer&gt;\n\n<\/details>\n$/,
  );
  assert.doesNotMatch(body, /Old change/);
});
