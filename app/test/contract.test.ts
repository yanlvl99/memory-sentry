// Decoder tests against the fixtures shared with the Rust tests.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test, { mock } from "node:test";
import { clearManualCap, fetchStatus, saveConfig, setManualCap, releaseProcess, releaseType } from "../src/api";
import {
  ApiError,
  API_VERSION,
  scopeKey,
  decodeActionResponse,
  decodeConfigResponse,
  decodeError,
  decodeStatus,
  limitScope,
} from "../src/contract";
import { strings } from "../src/i18n";
import { issueUrl, versionsText } from "../src/versions";
import { notify } from "../src/react";
import { decodeRelease, decodeReleases, decodeUpdateCache, fetchLatestUpdate, isNewerVersion, updateKey, validCachedUpdate } from "../src/update";

type Obj = Record<string, unknown>;

function fixture(name: string): unknown {
  return JSON.parse(readFileSync(join(process.cwd(), "..", "contract", "fixtures", name), "utf8"));
}

/** Mutable deep copy of the status fixture for negative cases. */
function statusFixture(): {
  helper: Obj;
  spotify: Obj;
  config: Obj;
  memory: { targets: Obj[] };
  [key: string]: unknown;
} {
  return JSON.parse(JSON.stringify(fixture("status.json")));
}

function throwsKind(fn: () => unknown, kind: ApiError["kind"], code?: string): void {
  assert.throws(
    fn,
    (err: unknown) =>
      err instanceof ApiError && err.kind === kind && (code === undefined || err.code === code),
  );
}

const REPO = "https://github.com/yanlvl99/memory-sentry";

function release(tag: string, assets: string[] = [], extra: Obj = {}): Obj {
  return {
    tag_name: tag,
    html_url: `${REPO}/releases/tag/${tag}`,
    published_at: "2026-12-20T00:00:00Z",
    assets: assets.map((name) => ({
      browser_download_url: `${REPO}/releases/download/${tag}/${name}`,
    })),
    ...extra,
  };
}

test("status fixture decodes with policy values intact", () => {
  const status = decodeStatus(fixture("status.json"));
  assert.equal(status.config.policy.minMB, 4);
  assert.equal(status.config.policy.maxMB, 256);
  assert.equal(status.memory.targets.length, 3);
  assert.equal(status.memory.targets[1]?.role, "Audio");
  assert.equal(status.memory.targets[1]?.limitMB, 46);
  assert.equal(status.memory.targets[0]?.defaultCapMB, 32);
  assert.equal(status.memory.targets[2]?.subLabel, "#7");
  assert.equal(status.memory.targets[2]?.tagManualCapMB, 40);
  assert.equal(status.memory.targets[2]?.roleManualCapMB, null);
  assert.equal(status.spotify.windowState, "minimized");
  assert.equal(status.helper.architecture, "x64");
  assert.equal(status.helper.commit, "0123456789abcdef0123456789abcdef01234567");
});

test("a partial manual-cap shape fails closed", () => {
  const partial = statusFixture();
  delete partial.memory.targets[2]!["tagManualCapMB"];
  throwsKind(() => decodeStatus(partial), "decode");
  const outOfRange = statusFixture();
  outOfRange.memory.targets[2]!["roleManualCapMB"] = 3;
  throwsKind(() => decodeStatus(outOfRange), "decode");
});

test("a missing or malformed helper commit decodes as unknown", () => {
  const old = statusFixture();
  delete old.helper["commit"];
  assert.equal(decodeStatus(old).helper.commit, "");
  for (const commit of ["", "main", "0123", 42, null]) {
    const payload = statusFixture();
    payload.helper["commit"] = commit;
    assert.equal(decodeStatus(payload).helper.commit, "", String(commit));
  }
});

test("an unknown architecture decodes instead of killing status", () => {
  const payload = statusFixture();
  payload.helper["architecture"] = "unsupported (0x0200)";
  assert.equal(decodeStatus(payload).helper.architecture, "unknown");
});

test("config fixture decodes", () => {
  const config = decodeConfigResponse(fixture("config.json"));
  assert.equal(config.enabled, true);
  assert.equal(config.optimizeWhenBackground, false);
  assert.equal(config.optimizeWhenMinimized, true);
  assert.equal(config.optimizeWhenHidden, true);
});

test("config with no trigger selected is a decode error", () => {
  const payload = JSON.parse(JSON.stringify(fixture("config.json"))) as { config: Obj };
  payload.config["optimizeWhenBackground"] = false;
  payload.config["optimizeWhenMinimized"] = false;
  payload.config["optimizeWhenHidden"] = false;
  throwsKind(() => decodeConfigResponse(payload), "decode");
});

test("error fixture becomes a typed ApiError", () => {
  const err = decodeError(fixture("error.json"), 400);
  assert.ok(err instanceof ApiError);
  assert.equal(err.kind, "http");
  assert.equal(err.code, "bad_request");
});

test("action response decodes the nested status", () => {
  const status = decodeActionResponse({
    ok: true,
    contractVersion: API_VERSION,
    status: fixture("status.json"),
  });
  assert.equal(status.helper.version, "1.0.0");
});

test("a different API version is incompatible, not a decode error", () => {
  const payload = statusFixture();
  throwsKind(() => decodeStatus({ ...payload, contractVersion: 1 }), "incompatible");
  throwsKind(() => decodeStatus({ ok: true }), "incompatible");
});

test("unknown enums are incompatible, malformed fields fail closed", () => {
  const payload = statusFixture();
  payload.memory.targets[0]!["role"] = "Nope";
  throwsKind(() => decodeStatus(payload), "incompatible");
  payload.memory.targets[0]!["role"] = "Main";
  payload.config["hiddenDelaySeconds"] = 999;
  assert.throws(
    () => decodeStatus(payload),
    (err: unknown) =>
      err instanceof ApiError && err.kind === "decode" && err.message.includes("hiddenDelaySeconds"),
  );
});

test("ok must be true on success payloads", () => {
  const payload = statusFixture();
  throwsKind(
    () => decodeStatus({ ...payload, ok: false, error: "Nope.", errorCode: "bad_request" }),
    "http",
    "bad_request",
  );
  throwsKind(() => decodeStatus({ ...payload, ok: undefined }), "decode");
});

test("unknown fields and unknown error codes are tolerated", () => {
  const payload = statusFixture();
  assert.equal(decodeStatus({ ...payload, futureField: 1 }).config.enabled, true);
  assert.equal(decodeError({ error: "x", errorCode: "future" }, 500).code, "unknown");
});

test("update versions compare as semver, prereleases included", () => {
  assert.equal(isNewerVersion("1.0.0-rc.12", "1.0.0-rc.11"), true);
  assert.equal(isNewerVersion("1.0.0-rc.11", "1.0.0-rc.12"), false);
  assert.equal(isNewerVersion("1.0.0", "1.0.0-rc.12"), true);
  assert.equal(isNewerVersion("1.0.0-rc.12", "1.0.0"), false);
  assert.equal(isNewerVersion("1.0.0-rc.12", "1.0.0-rc.12"), false);
  assert.equal(isNewerVersion("garbage", "1.0.0-rc.11"), false);
});

test("a newer GitHub release decodes with the x64 MSI preferred", () => {
  const update = decodeRelease(
    release("v1.0.0-rc.12", [], {
      prerelease: true,
      name: "Memory Sentry 1.0.0-rc.12",
      body: "## What changed\n- Caps active audio\n- [Docs](https://example.com)\n\nFull changelog: x",
      published_at: "2026-12-20T00:00:00Z",
      assets: [
        { browser_download_url: `${REPO}/releases/download/v1.0.0-rc.12/app-arm64.msi` },
        { browser_download_url: `${REPO}/releases/download/v1.0.0-rc.12/app-x64.msi` },
        { browser_download_url: "https://evil.example/app-x64.msi" },
      ],
    }),
    "1.0.0-rc.11",
    "x64",
    "",
  );
  assert.equal(update?.version, "1.0.0-rc.12");
  assert.deepEqual(update?.notes, ["Caps active audio", "Docs"]);
  assert.match(update?.downloadUrl ?? "", /app-x64\.msi$/);
  const arm = decodeRelease(release("v1.0.0-rc.12", ["app-x64.msi", "app-arm64.msi"]), "1.0.0-rc.11", "arm64", "");
  assert.match(arm?.downloadUrl ?? "", /app-arm64\.msi$/);
  const long = decodeRelease(
    release("v1.0.0-rc.12", [], {
      body: Array.from({ length: 18 }, (_, i) => `- Change ${i + 1}`).join("\n"),
    }),
    "1.0.0-rc.11",
    "x64",
    "",
  );
  assert.equal(long?.notes.length, 18);
  assert.equal(decodeRelease({ tag_name: "v1.0.0-rc.12", html_url: "https://evil.example/x" }, "1.0.0-rc.11", "x64", ""), null);
});

test("a draft release is ignored, and notes are capped", () => {
  assert.equal(decodeRelease(release("v1.0.0-rc.12", [], { draft: true }), "1.0.0-rc.11", "x64", ""), null);
  const many = decodeRelease(
    release("v1.0.0-rc.12", [], { body: Array.from({ length: 60 }, (_, i) => `- Change ${i}`).join("\n") }),
    "1.0.0-rc.11",
    "x64",
    "",
  );
  assert.equal(many?.notes.length, 50);
  const longLine = decodeRelease(
    release("v1.0.0-rc.12", [], { body: `- ${"x".repeat(2100)}` }),
    "1.0.0-rc.11",
    "x64",
    "",
  );
  assert.equal(longLine?.notes[0]?.length, 2000);
});

test("release notes are the changelog bullets, not the folded pull requests", () => {
  const update = decodeRelease(
    release("v1.0.0-rc.12", [], {
      prerelease: true,
      body: [
        "**Release candidate.** Intro text.",
        "",
        "## What's changed",
        "",
        "- Installer does a thing (PR #119).",
        "- Dashboard does another.",
        "",
        "<details>",
        "<summary><b>Pull requests</b></summary>",
        "",
        "- [#119](https://github.com/yanlvl99/memory-sentry/pull/119) — chore: thing",
        "",
        "</details>",
      ].join("\n"),
    }),
    "1.0.0-rc.11",
    "x64",
    "",
  );
  assert.deepEqual(update?.notes, [
    "Installer does a thing (PR #119).",
    "Dashboard does another.",
  ]);
});

test("cached updates are revalidated before use", () => {
  const good = {
    version: "1.0.0",
    architecture: "x64",
    notes: ["a"],
    url: `${REPO}/releases/tag/v1.0.0`,
    downloadUrl: `${REPO}/releases/download/v1.0.0/app-x64.msi`,
    publishedAt: "2026-12-20T00:00:00Z",
  };
  assert.equal(validCachedUpdate(good, "0.9.0", "x64", "")?.version, "1.0.0");
  assert.equal(validCachedUpdate({ ...good, downloadUrl: "https://evil.example/app.msi" }, "0.9.0", "x64", ""), null);
  assert.equal(validCachedUpdate({ ...good, url: "https://evil.example/x" }, "0.9.0", "x64", ""), null);
  assert.equal(validCachedUpdate(good, "1.0.0", "x64", ""), null);
  assert.equal(validCachedUpdate({ ...good, notes: [42] }, "0.9.0", "x64", ""), null);
  assert.equal(validCachedUpdate({ ...good, architecture: "unknown" }, "0.9.0", "x64", ""), null);
  assert.equal(validCachedUpdate({ ...good, url: `${REPO}/../../evil` }, "0.9.0", "x64", ""), null);
  assert.equal(
    validCachedUpdate({ ...good, downloadUrl: `${REPO}/%2e%2e/%2e%2e/evil-x64.msi` }, "0.9.0", "x64", ""),
    null,
  );
  // Links must name the cached version and the installed architecture.
  assert.equal(validCachedUpdate(good, "0.9.0", "arm64", ""), null);
  assert.equal(
    validCachedUpdate({ ...good, downloadUrl: `${REPO}/releases/download/v9.9.9/app-x64.msi` }, "0.9.0", "x64", ""),
    null,
  );
  assert.equal(
    validCachedUpdate({ ...good, downloadUrl: `${REPO}/releases/download/v1.0.0/app-arm64.msi` }, "0.9.0", "x64", ""),
    null,
  );
  assert.equal(
    validCachedUpdate({ ...good, url: `${REPO}/releases/tag/v9.9.9` }, "0.9.0", "x64", ""),
    null,
  );
  assert.equal(
    validCachedUpdate({ ...good, url: "https://user@github.com/yanlvl99/memory-sentry/releases/tag/v1.0.0" }, "0.9.0", "x64", ""),
    null,
  );
  // Release-page fallback, including an unknown installed architecture.
  assert.equal(validCachedUpdate({ ...good, downloadUrl: good.url }, "0.9.0", "x64", "")?.downloadUrl, good.url);
  const unknown = { ...good, architecture: "unknown", downloadUrl: good.url };
  assert.equal(validCachedUpdate(unknown, "0.9.0", "unknown", "")?.version, "1.0.0");
  assert.equal(validCachedUpdate({ ...unknown, downloadUrl: good.downloadUrl }, "0.9.0", "unknown", ""), null);
  assert.equal(validCachedUpdate({ ...good, publishedAt: "not a date" }, "0.9.0", "x64", ""), null);
  assert.equal(validCachedUpdate({ ...good, publishedAt: "" }, "0.9.0", "x64", ""), null);
  // Tag form must match between the page and the download.
  assert.equal(
    validCachedUpdate({ ...good, downloadUrl: `${REPO}/releases/download/1.0.0/app-x64.msi` }, "0.9.0", "x64", ""),
    null,
  );
  // No percent-encoding in the installer filename.
  assert.equal(
    validCachedUpdate({ ...good, downloadUrl: `${REPO}/releases/download/v1.0.0/app%20-x64.msi` }, "0.9.0", "x64", ""),
    null,
  );
});

test("update URLs cannot traverse out of the repository", () => {
  for (const escape of ["../../evil", "%2e%2e/%2e%2e/evil"]) {
    assert.equal(
      decodeRelease({ tag_name: "v1.0.0", html_url: `${REPO}/${escape}` }, "0.9.0", "x64", ""),
      null,
    );
    const update = decodeRelease(
      release("v1.0.0", [], {
        assets: [{ browser_download_url: `${REPO}/${escape}-x64.msi` }],
      }),
      "0.9.0",
      "x64",
      "",
    );
    assert.equal(update?.downloadUrl, update?.url);
  }
});

test("prerelease installs see prereleases, stable installs do not", () => {
  const list = [
    release("v1.0.0-rc.12", [], { prerelease: true }),
    release("v1.0.0-rc.11", [], { prerelease: true }),
    release("v0.9.0", [], { prerelease: false }),
  ];
  assert.equal(decodeReleases(list, "1.0.0-rc.11", "x64", "")?.version, "1.0.0-rc.12");
  assert.equal(decodeReleases(list, "0.9.0", "x64", ""), null);
});

test("the same version with a different commit is an update, unknown commits never are", () => {
  const installed = "a".repeat(40);
  const target = "b".repeat(40);
  const same = (extra: Obj, currentCommit = installed) =>
    decodeRelease(
      release("v1.0.0-rc.12", [], { prerelease: true, ...extra }),
      "1.0.0-rc.12",
      "x64",
      currentCommit,
    );
  assert.equal(same({ target_commitish: target })?.commit, target);
  assert.equal(updateKey(same({ target_commitish: target })!), `1.0.0-rc.12@${target}`);
  assert.equal(same({ target_commitish: installed }), null);
  assert.equal(same({ target_commitish: installed.toUpperCase() }), null);
  // A branch target, a short hash or no target names no build.
  for (const targetCommitish of ["main", "", "b".repeat(39), undefined]) {
    assert.equal(same({ target_commitish: targetCommitish }), null, String(targetCommitish));
  }
  // Without a known installed commit there is nothing to differ from.
  for (const currentCommit of ["", "main", "a".repeat(39)]) {
    assert.equal(same({ target_commitish: target }, currentCommit), null, currentCommit);
  }
  // A lower version never counts, whatever its commit.
  assert.equal(
    decodeRelease(release("v1.0.0-rc.11", [], { target_commitish: target }), "1.0.0-rc.12", "x64", installed),
    null,
  );
  // A newer version still counts with no commit on either side.
  const newer = decodeRelease(release("v1.0.0", [], { target_commitish: "main" }), "0.9.0", "x64", "");
  assert.equal(newer?.version, "1.0.0");
  assert.equal(newer?.commit, "");
  assert.equal(updateKey(newer!), "1.0.0");
  // The prerelease list finds a same-version re-release too.
  const list = [release("v1.0.0-rc.12", [], { prerelease: true, target_commitish: target })];
  assert.equal(decodeReleases(list, "1.0.0-rc.12", "x64", installed)?.commit, target);
  assert.equal(decodeReleases(list, "1.0.0-rc.12", "x64", target), null);
});

test("the release body marker wins over the stale target commit", () => {
  const installed = "a".repeat(40);
  const target = "b".repeat(40);
  const body = (marker: string) =>
    `## What's changed\n\n- A change.\n\n<details>\n<summary><b>Pull requests</b></summary>\n\n- No pull requests.\n\n</details>\n\n<!-- memory-sentry-build: ${marker} -->\n`;
  const decode = (extra: Obj) =>
    decodeRelease(
      release("v1.0.0-rc.12", [], { prerelease: true, ...extra }),
      "1.0.0-rc.12",
      "x64",
      installed,
    );
  // Re-release: the tag target still names the installed build, the
  // rewritten body names the new one.
  const update = decode({ target_commitish: installed, body: body(target) });
  assert.equal(update?.commit, target);
  assert.deepEqual(update?.notes, ["A change."]);
  // Marker equal to the installed build: no update, even if the target
  // commit differs (no fallback once a marker is present).
  assert.equal(decode({ target_commitish: target, body: body(installed) }), null);
  // A malformed marker names no build; a branch target does not either.
  for (const bad of ["main", "b".repeat(39), ""]) {
    assert.equal(decode({ target_commitish: "main", body: body(bad) }), null, bad);
    assert.equal(decode({ target_commitish: target, body: body(bad) }), null, bad);
  }
  // Without the folded pull-request block the marker still stays hidden.
  const plain = decode({
    target_commitish: "main",
    body: `- A change.\n\n<!-- memory-sentry-build: ${target} -->\n`,
  });
  assert.equal(plain?.commit, target);
  assert.deepEqual(plain?.notes, ["A change."]);
});

test("the update cache is bound to the installed commit", () => {
  const now = 1_800_000_000_000;
  const installed = "a".repeat(40);
  const target = "b".repeat(40);
  const update = {
    version: "1.0.0",
    commit: target,
    architecture: "x64",
    notes: ["a"],
    url: `${REPO}/releases/tag/v1.0.0`,
    downloadUrl: `${REPO}/releases/download/v1.0.0/app-x64.msi`,
    publishedAt: "2026-12-20T00:00:00Z",
  };
  const cache = { at: now, installed: "1.0.0", commit: installed, update };
  assert.equal(decodeUpdateCache(cache, "1.0.0", "x64", now, installed)?.update?.commit, target);
  // Same version, another installed build: the cache no longer applies.
  assert.equal(decodeUpdateCache(cache, "1.0.0", "x64", now, target), null);
  assert.equal(decodeUpdateCache(cache, "1.0.0", "x64", now, ""), null);
  // An old envelope without a commit cannot resurrect a same-version update.
  const { commit: _dropped, ...oldCache } = cache;
  assert.equal(decodeUpdateCache(oldCache, "1.0.0", "x64", now, installed), null);
  // Nor can an old cached update that carries no release commit.
  const { commit: _releaseCommit, ...oldUpdate } = update;
  assert.equal(
    decodeUpdateCache({ ...cache, update: oldUpdate }, "1.0.0", "x64", now, installed),
    null,
  );
  // A cached "no update" from another build does not suppress the check.
  assert.equal(
    decodeUpdateCache({ at: now, installed: "1.0.0", commit: target, update: null }, "1.0.0", "x64", now, installed),
    null,
  );
  assert.deepEqual(
    decodeUpdateCache({ at: now, installed: "1.0.0", commit: installed, update: null }, "1.0.0", "x64", now, installed),
    { update: null, fresh: true },
  );
  // With no known installed commit, an old cache still serves a newer version.
  const oldNewer = { at: now, installed: "0.9.0", update: oldUpdate };
  assert.equal(decodeUpdateCache(oldNewer, "0.9.0", "x64", now, "")?.update?.version, "1.0.0");
});

test("action bodies carry scope exactly", async () => {
  const bodies: unknown[] = [];
  const original = globalThis.fetch;
  globalThis.fetch = (async (_url: unknown, init?: { body?: string }) => {
    bodies.push(JSON.parse(init?.body ?? "null"));
    return {
      ok: true,
      status: 200,
      json: async () => ({ ok: true, contractVersion: API_VERSION, status: fixture("status.json") }),
    };
  }) as typeof fetch;
  try {
    await setManualCap("Renderer", 80, "#7");
    await setManualCap("Renderer", 40);
    await clearManualCap("Renderer", "#7");
    await releaseProcess(4311, "123");
    await releaseType("Renderer");
    const config = decodeConfigResponse(fixture("config.json"));
    globalThis.fetch = (async (_url: unknown, init?: { body?: string }) => {
      bodies.push(JSON.parse(init?.body ?? "null"));
      return { ok: true, status: 200, json: async () => fixture("config.json") };
    }) as typeof fetch;
    await saveConfig(config);
  } finally {
    globalThis.fetch = original;
  }
  assert.deepEqual(bodies, [
    { action: "setManualCap", role: "Renderer", capMB: 80, tag: "#7" },
    { action: "setManualCap", role: "Renderer", capMB: 40 },
    { action: "clearManualCap", role: "Renderer", tag: "#7" },
    { action: "trimProcess", pid: 4311, creation: "123" },
    { action: "trimRole", role: "Renderer" },
    {
      enabled: true,
      hiddenDelaySeconds: 2,
      refreshIntervalMs: 1000,
      optimizeWhenBackground: false,
      optimizeWhenMinimized: true,
      optimizeWhenHidden: true,
    },
  ]);
  assert.ok(scopeKey("Renderer", "#7") !== scopeKey("Renderer", "#3"));
});

test("notify falls back when the host is missing, incomplete or throws", () => {
  const host = globalThis as { Spicetify?: unknown };
  const original = host.Spicetify;
  try {
    delete host.Spicetify;
    assert.equal(notify("hi"), false);
    host.Spicetify = {};
    assert.equal(notify("hi"), false);
    const calls: unknown[][] = [];
    host.Spicetify = { showNotification: (...args: unknown[]) => calls.push(args) };
    assert.equal(notify("done"), true);
    assert.equal(notify("bad", true), true);
    assert.deepEqual(calls, [["done", false, 4000], ["bad", true, 8000]]);
    host.Spicetify = { showNotification: () => { throw new Error("host"); } };
    assert.equal(notify("hi"), false);
  } finally {
    if (original === undefined) delete host.Spicetify;
    else host.Spicetify = original;
  }
});

test("the fetch timeout covers a stalled body, local and GitHub", async () => {
  const original = globalThis.fetch;
  // Headers arrive at once; the body only settles when the signal aborts.
  globalThis.fetch = ((_url: unknown, init?: { signal: AbortSignal }) =>
    Promise.resolve({
      ok: true,
      status: 200,
      json: () =>
        new Promise((_resolve, reject) => {
          if (init?.signal.aborted) reject(new Error("aborted"));
          else init?.signal.addEventListener("abort", () => reject(new Error("aborted")));
        }),
    })) as typeof fetch;
  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    const local = assert.rejects(fetchStatus(), (err: unknown) =>
      err instanceof ApiError && err.kind === "network");
    mock.timers.tick(5000);
    await local;
    const github = assert.rejects(fetchLatestUpdate("1.0.0", "x64", ""), /aborted/);
    mock.timers.tick(5000);
    await github;
  } finally {
    mock.timers.reset();
    globalThis.fetch = original;
  }
});

test("a fresh release is bound like a cached one", () => {
  // The page must name this version, inside the repository.
  for (const html_url of [
    `${REPO}/releases/tag/v9.9.9`,
    `${REPO}/issues/1`,
    `${REPO}/releases/tag/v1.0.0?x=1`,
  ]) {
    assert.equal(decodeRelease({ ...release("v1.0.0"), html_url }, "0.9.0", "x64", ""), null);
  }
  // published_at must be a real date.
  for (const published_at of ["", "not a date", "2026-13-40T00:00:00Z", undefined]) {
    assert.equal(decodeRelease({ ...release("v1.0.0"), published_at }, "0.9.0", "x64", ""), null);
  }
  // Assets outside this tag/architecture fall back to the release page.
  const fallback = (assets: string[], architecture = "x64") =>
    decodeRelease(release("v1.0.0", [], {
      assets: assets.map((browser_download_url) => ({ browser_download_url })),
    }), "0.9.0", architecture, "");
  for (const asset of [
    `${REPO}/releases/download/v9.9.9/app-x64.msi`,
    `${REPO}/releases/download/1.0.0/app-x64.msi`,
    `${REPO}/releases/download/v1.0.0/app-arm64.msi`,
    `${REPO}/releases/download/v1.0.0/app-x64.msi?x=1`,
    `${REPO}/releases/download/v1.0.0/sub/app-x64.msi`,
    `${REPO}/releases/download/v1.0.0/app%2f..-x64.msi`,
    `${REPO}/releases/download/v1.0.0/-x64.msi`,
  ]) {
    const update = fallback([asset]);
    assert.equal(update?.downloadUrl, update?.url, asset);
  }
  // Unknown architecture never offers an installer, even a matching name.
  const unknown = fallback([`${REPO}/releases/download/v1.0.0/app-unknown.msi`], "unknown");
  assert.equal(unknown?.downloadUrl, unknown?.url);
  assert.equal(unknown?.architecture, "unknown");
});

test("a future or infinite cache timestamp is rejected, not fresh forever", () => {
  const now = 1_800_000_000_000;
  const cache = (at: unknown) => ({ at, installed: "0.9.0", update: null });
  for (const at of [now + 1, Infinity, -Infinity, NaN, 0, -1, "now", undefined]) {
    assert.equal(decodeUpdateCache(cache(at), "0.9.0", "x64", now, ""), null, String(at));
  }
  // JSON.parse turns 1e999 into Infinity; that path is rejected too.
  assert.equal(
    decodeUpdateCache(JSON.parse('{"at":1e999,"installed":"0.9.0","update":null}'), "0.9.0", "x64", now, ""),
    null,
  );
  assert.deepEqual(decodeUpdateCache(cache(now), "0.9.0", "x64", now, ""), { update: null, fresh: true });
  assert.deepEqual(
    decodeUpdateCache(cache(now - 86400000), "0.9.0", "x64", now, ""),
    { update: null, fresh: false },
  );
  assert.equal(decodeUpdateCache(cache(now), "1.0.0", "x64", now, ""), null);
  assert.equal(decodeUpdateCache(null, "0.9.0", "x64", now, ""), null);
});

test("a scope aggregates its distinct automatic defaults", () => {
  const status = decodeStatus(fixture("status.json"));
  const renderer = status.memory.targets[2]!;
  // Same role, one process on the audio floor: both defaults, sorted,
  // whichever process comes first.
  const audio = { ...renderer, pid: 9999, defaultCapMB: 46 };
  const plain = { ...renderer, pid: 8888, tagManualCapMB: null, roleManualCapMB: null };
  assert.deepEqual(limitScope([plain, audio]), { pinned: null, inherited: [32, 46] });
  assert.deepEqual(limitScope([audio, plain]), { pinned: null, inherited: [32, 46] });
  // A tag scope inherits the role limit when one is set, else the defaults.
  const rolePinned = { ...plain, roleManualCapMB: 40 };
  assert.deepEqual(limitScope([rolePinned, audio], "#7"), { pinned: null, inherited: [40] });
  assert.deepEqual(limitScope([renderer], "#7"), { pinned: 40, inherited: [32] });
});

test("offline paths keep their backslashes in both languages", () => {
  for (const localeStrings of [strings.en, strings.pt]) {
    assert.ok(localeStrings.offlineStep2.includes("%LOCALAPPDATA%\\Programs\\MemorySentryForSpicetify"));
    assert.ok(localeStrings.statusError.includes("%LOCALAPPDATA%\\MemorySentryForSpicetify\\logs"));
  }
});

test("versions text and prefilled issue url carry no host data beyond versions", () => {
  const versions = versionsText("1.0.0-rc.12", "Windows 11 (build 26100)", "1.3.9.123", "0123456789abcdef0123456789abcdef01234567", "arm64");
  assert.equal(versions, "Memory Sentry: 1.0.0-rc.12 (0123456)\nSpotify: 1.3.9.123\nWindows: Windows 11 (build 26100)\nSpicetify: unknown\nArchitecture: arm64");
  const bad = versionsText("1.0.0-rc.12", "Windows 11 (build 26100)", "C:\\Users\\x\\Spotify.exe", "main", "C:\\x");
  assert.ok(bad.startsWith("Memory Sentry: 1.0.0-rc.12\nSpotify: unknown") && bad.endsWith("Architecture: unknown"));
  const url = issueUrl(versions, "{\"ok\":true}");
  assert.ok(url?.startsWith("https://github.com/yanlvl99/memory-sentry/issues/new?template=plugin-bug.yml&"));
  assert.ok(url?.includes(encodeURIComponent("Spotify: 1.3.9.123").replace(/%20/g, "+")));
  assert.equal(issueUrl(versions, "x".repeat(7000)), null);
  assert.equal(decodeStatus(fixture("status.json")).helper.windowsVersion, "Windows 11 (build 26100)");
  const old = statusFixture(); delete old.helper["windowsVersion"]; old.spotify["version"] = null;
  assert.equal(decodeStatus(old).helper.windowsVersion, "unknown");
  assert.equal(decodeStatus(old).spotify.version, "unknown");
  assert.equal(decodeStatus(fixture("status.json")).spotify.version, "1.3.9.123");
});

test("manifest carries the hollow and filled mark in currentColor", () => {
  const manifest = JSON.parse(readFileSync(join(process.cwd(), "manifest.json"), "utf8"));
  assert.deepEqual(Object.keys(manifest).sort(), ["active-icon", "icon", "name", "subfiles"]);
  assert.equal(manifest.name, "Memory Sentry");
  assert.deepEqual(manifest.subfiles, []);
  for (const svg of [manifest.icon, manifest["active-icon"]]) {
    assert.ok(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">'));
    assert.equal(svg.match(/<rect /g)?.length, 4);
    assert.ok(!/<script|href=|url\(/.test(svg));
  }
  assert.ok(manifest.icon.includes('fill="none" stroke="currentColor"'));
  assert.ok(manifest["active-icon"].includes('fill="currentColor"'));
  assert.ok(manifest.icon !== manifest["active-icon"]);
});

test("narrow layout clips neither limit nor slider", () => {
  const css = readFileSync(join(process.cwd(), "style.css"), "utf8").replaceAll("\r\n", "\n");
  assert.ok(css.includes("minmax(96px, 1fr) 104px minmax(120px, 220px) 32px"));
  assert.ok(css.includes("flex-wrap: wrap"));
  assert.ok(css.includes("minmax(0, 80px) minmax(48px, 1fr) minmax(0, 80px) 100px"));
  assert.ok(css.includes("container-type: inline-size"));
  assert.ok(css.includes("@container (max-width: 331px)"));
  assert.ok(css.includes("align-items: center;\n  gap: 8px 24px;\n  padding: 16px 0;"));
  assert.ok(css.includes("justify-content: center; gap: 8px; }"));
});
