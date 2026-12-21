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
  assert.throws(() => changelogSection(changelog, "1.0.0-rc.10"), /no section/);
  assert.throws(
    () => changelogSection("## 1.0.0\n\nA paragraph.\n", "1.0.0"),
    /one "- " bullet/,
  );
});

test("pull requests come from merge subjects, once, in order", () => {
  assert.deepEqual(
    pullRequestNumbers([
      "Merge pull request #137 from yanlvl99/chore/release-notes-body",
      "Merge pull request #136 from yanlvl99/policy/renderer-network-floors",
      "Merge pull request #137 from yanlvl99/chore/release-notes-body",
      "fix: reference an issue (#118)",
    ]),
    [136, 137],
  );
});

test("previous tag for the unreleased rc.12 is rc.11", () => {
  const tags = ["v1.0.0-rc.10", "v1.0.0-rc.11", "nightly-2026-01-01"];
  assert.equal(previousTag(tags, "1.0.0-rc.12"), "v1.0.0-rc.11");
  assert.equal(previousTag(tags, "1.0.0"), "v1.0.0-rc.11");
  assert.equal(previousTag(tags, "1.0.0-rc.10"), undefined);
});

test("release body is the changelog with pull requests folded at the end", () => {
  const body = renderReleaseNotes("1.0.0-rc.12", changelog, [
    { number: 137, title: "Build the [release] <body>", url: "https://github.com/yanlvl99/memory-sentry/pull/137", author: "yanlvl99" },
  ]);
  assert.match(body, /^\*\*Release candidate\.\*\*/);
  assert.match(body, /## What's changed\n\n- First change\.\n- Second change\./);
  assert.match(
    body,
    /<details>\n<summary><b>Pull requests<\/b><\/summary>\n\n- \[#137\]\(https:\/\/github\.com\/yanlvl99\/memory-sentry\/pull\/137\) — Build the \\\[release\\\] &lt;body&gt; by @yanlvl99\n\n<\/details>\n$/,
  );
  assert.doesNotMatch(body, /Old change/);
  assert.match(body, /## Code signing policy\n\nCode signing is not set up yet, and current downloads are unsigned\. Once the project is approved:\n\nFree code signing provided by SignPath\.io, certificate by SignPath Foundation\./);
  assert.match(body, /- Approvers: \[yanlvl99\]\(https:\/\/github\.com\/yanlvl99\)/);
});

test("build commit marker rides at the end of the body, only when valid", () => {
  const sha = "b".repeat(40);
  const body = renderReleaseNotes("1.0.0-rc.12", changelog, [], sha);
  assert.match(body, new RegExp(`</details>\n\n<!-- memory-sentry-build: ${sha} -->\n$`));
  // Uppercase is normalized; a local preview without a SHA invents nothing.
  assert.match(
    renderReleaseNotes("1.0.0-rc.12", changelog, [], sha.toUpperCase()),
    new RegExp(`memory-sentry-build: ${sha}`),
  );
  for (const invalid of ["", "main", "b".repeat(39), undefined]) {
    assert.doesNotMatch(
      renderReleaseNotes("1.0.0-rc.12", changelog, [], invalid),
      /memory-sentry-build/,
      String(invalid),
    );
  }
});
