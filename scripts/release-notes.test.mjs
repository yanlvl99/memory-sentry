import assert from "node:assert/strict";
import test from "node:test";
import { changelogSection, pullRequestNumbers, renderReleaseNotes } from "./release-notes.mjs";

const changelog = `# Changelog

## 1.0.0-rc.12

- First change.
- Second change.

## 1.0.0-rc.11 — Older

- Old change.
`;

test("changelog section stops at the next version", () => {
  assert.equal(changelogSection(changelog, "1.0.0-rc.12"), "- First change.\n- Second change.");
  assert.throws(() => changelogSection(changelog, "1.0.0-rc.13"), /no section/);
});

test("pull requests come from merge and squash subjects, once, in order", () => {
  assert.deepEqual(
    pullRequestNumbers([
      "Merge pull request #134 from yanlvl99/feat/msi-icon",
      "fix: something (#133)",
      "Merge pull request #134 from yanlvl99/feat/msi-icon",
      "docs: mention #999 in passing",
    ]),
    [133, 134],
  );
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
