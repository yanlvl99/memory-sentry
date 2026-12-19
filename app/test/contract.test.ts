// Decoder tests against the fixtures shared with the Rust contract test.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { clearManualCap, setManualCap, trimProcess, trimRole } from "../src/api";
import {
  ApiError,
  effectiveCapMB,
  scopeKey,
  decodeActionResponse,
  decodeConfigResponse,
  decodeError,
  decodeStatus,
} from "../src/contract";
import { decodeRelease, decodeReleases, isNewerVersion } from "../src/update";

function fixture(name: string): unknown {
  return JSON.parse(readFileSync(join(process.cwd(), "..", "contract", "fixtures", name), "utf8"));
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
});

test("legacy server payload decodes as role cap and flags legacy", () => {
  const payload = JSON.parse(JSON.stringify(fixture("status.json"))) as {
    memory: { targets: Record<string, unknown>[] };
  };
  for (const target of payload.memory.targets) {
    delete target["roleManualCapMB"];
    delete target["tagManualCapMB"];
  }
  payload.memory.targets[2]!["manualCapMB"] = 40;
  const status = decodeStatus(payload);
  assert.equal(status.legacyServer, true);
  assert.equal(status.memory.targets[2]?.roleManualCapMB, 40);
  assert.equal(status.memory.targets[2]?.tagManualCapMB, null);
  assert.equal(decodeStatus(fixture("status.json")).legacyServer, false);
  const partial = JSON.parse(JSON.stringify(fixture("status.json"))) as {
    memory: { targets: Record<string, unknown>[] };
  };
  delete partial.memory.targets[2]!["tagManualCapMB"];
  assert.throws(() => decodeStatus(partial), (err: unknown) => err instanceof ApiError);
  const contradictory = JSON.parse(JSON.stringify(fixture("status.json"))) as {
    memory: { targets: Record<string, unknown>[] };
  };
  contradictory.memory.targets[2]!["manualCapMB"] = 40;
  assert.throws(() => decodeStatus(contradictory), (err: unknown) => err instanceof ApiError);
  const mixed = JSON.parse(JSON.stringify(fixture("status.json"))) as {
    memory: { targets: Record<string, unknown>[] };
  };
  delete mixed.memory.targets[0]!["roleManualCapMB"];
  delete mixed.memory.targets[0]!["tagManualCapMB"];
  assert.equal(decodeStatus(mixed).legacyServer, true);
  const empty = JSON.parse(JSON.stringify(fixture("status.json"))) as {
    memory: { targets: unknown[] };
  };
  empty.memory.targets = [];
  assert.equal(decodeStatus(empty).legacyServer, true);
  const outOfRange = JSON.parse(JSON.stringify(fixture("status.json"))) as {
    memory: { targets: Record<string, unknown>[] };
  };
  outOfRange.memory.targets[2]!["roleManualCapMB"] = 3;
  outOfRange.memory.targets[2]!["manualCapMB"] = 3;
  assert.throws(() => decodeStatus(outOfRange), (err: unknown) => err instanceof ApiError);
});

test("config fixture decodes", () => {
  const config = decodeConfigResponse(fixture("config.json"));
  assert.equal(config.enabled, true);
  assert.equal(config.optimizeWhenHidden, false);
});

test("error fixture becomes a typed ApiError", () => {
  const err = decodeError(fixture("error.json"), 400);
  assert.ok(err instanceof ApiError);
  assert.equal(err.kind, "http");
  assert.equal(err.code, "bad_request");
  assert.equal(err.status, 400);
});

test("action response decodes the nested status", () => {
  const status = decodeActionResponse({
    ok: true,
    contractVersion: 1,
    status: fixture("status.json"),
  });
  assert.equal(status.helper.version, "1.0.0");
});

test("a different contract version is incompatible, not a decode error", () => {
  const payload = fixture("status.json") as Record<string, unknown>;
  assert.throws(
    () => decodeStatus({ ...payload, contractVersion: 2 }),
    (err: unknown) => err instanceof ApiError && err.kind === "incompatible",
  );
  assert.throws(
    () => decodeStatus({ ok: true }),
    (err: unknown) => err instanceof ApiError && err.kind === "incompatible",
  );
});

test("unknown enums are incompatible, malformed fields fail closed", () => {
  const payload = JSON.parse(JSON.stringify(fixture("status.json"))) as {
    memory: { targets: Record<string, unknown>[] };
    config: Record<string, unknown>;
  };
  payload.memory.targets[0]!["role"] = "Nope";
  assert.throws(
    () => decodeStatus(payload),
    (err: unknown) => err instanceof ApiError && err.kind === "incompatible",
  );
  payload.memory.targets[0]!["role"] = "Main";
  payload.config["hiddenDelaySeconds"] = 999;
  assert.throws(
    () => decodeStatus(payload),
    (err: unknown) =>
      err instanceof ApiError && err.kind === "decode" && err.message.includes("hiddenDelaySeconds"),
  );
});

test("ok must be true on success payloads", () => {
  const payload = fixture("status.json") as Record<string, unknown>;
  assert.throws(
    () => decodeStatus({ ...payload, ok: false, error: "Nope.", errorCode: "bad_request" }),
    (err: unknown) => err instanceof ApiError && err.kind === "http" && err.code === "bad_request",
  );
  assert.throws(
    () => decodeStatus({ ...payload, ok: undefined }),
    (err: unknown) => err instanceof ApiError && err.kind === "decode",
  );
});

test("unknown fields and unknown error codes are tolerated", () => {
  const payload = fixture("status.json") as Record<string, unknown>;
  assert.equal(decodeStatus({ ...payload, futureField: 1 }).config.enabled, true);
  assert.equal(decodeError({ error: "x", errorCode: "future" }, 500).code, "unknown");
});

test("update versions compare as semver, prereleases included", () => {
  assert.equal(isNewerVersion("1.0.0-rc.13", "1.0.0-rc.12"), true);
  assert.equal(isNewerVersion("1.0.0", "1.0.0-rc.12"), true);
  assert.equal(isNewerVersion("1.0.0-rc.12", "1.0.0"), false);
  assert.equal(isNewerVersion("1.0.0-rc.12", "1.0.0-rc.12"), false);
  assert.equal(isNewerVersion("garbage", "1.0.0"), false);
});

test("a newer GitHub release decodes with the x64 MSI preferred", () => {
  const update = decodeRelease(
    {
      tag_name: "v1.0.0",
      name: "Memory Sentry 1.0.0",
      body: "## What changed\n- Caps active audio\n- [Docs](https://example.com)\n\nFull changelog: x",
      html_url: "https://github.com/yanlvl99/memory-sentry/releases/tag/v1.0.0",
      published_at: "2026-12-20T00:00:00Z",
      assets: [
        { browser_download_url: "https://github.com/yanlvl99/memory-sentry/releases/download/v1.0.0/app-arm64.msi" },
        { browser_download_url: "https://github.com/yanlvl99/memory-sentry/releases/download/v1.0.0/app-x64.msi" },
        { browser_download_url: "https://evil.example/app-x64.msi" },
      ],
    },
    "1.0.0-rc.12",
  );
  assert.equal(update?.version, "1.0.0");
  assert.deepEqual(update?.notes, ["Caps active audio", "Docs"]);
  assert.match(update?.downloadUrl ?? "", /app-x64\.msi$/);
  const arm = decodeRelease(
    {
      tag_name: "v1.0.0",
      html_url: "https://github.com/yanlvl99/memory-sentry/releases/tag/v1.0.0",
      assets: [
        { browser_download_url: "https://github.com/yanlvl99/memory-sentry/releases/download/v1.0.0/app-x64.msi" },
        { browser_download_url: "https://github.com/yanlvl99/memory-sentry/releases/download/v1.0.0/app-arm64.msi" },
      ],
    },
    "0.9.0",
    "arm64",
  );
  assert.match(arm?.downloadUrl ?? "", /app-arm64\.msi$/);
  const long = decodeRelease(
    {
      tag_name: "v1.0.0",
      body: Array.from({ length: 18 }, (_, i) => `- Change ${i + 1}`).join("\n"),
      html_url: "https://github.com/yanlvl99/memory-sentry/releases/tag/v1.0.0",
      assets: [],
    },
    "0.9.0",
  );
  assert.equal(long?.notes.length, 18);
  assert.equal(decodeRelease({ tag_name: "v1.0.0", html_url: "https://evil.example/x" }, "0.9.0"), null);
});

test("prerelease installs see prereleases, stable installs do not", () => {
  const list = [
    { tag_name: "v1.0.0-rc.13", prerelease: true, html_url: "https://github.com/yanlvl99/memory-sentry/releases/tag/v1.0.0-rc.13", assets: [] },
    { tag_name: "v0.9.0", prerelease: false, html_url: "https://github.com/yanlvl99/memory-sentry/releases/tag/v0.9.0", assets: [] },
    { tag_name: "v1.0.0-rc.14", prerelease: true, draft: true, html_url: "https://github.com/yanlvl99/memory-sentry/releases/tag/v1.0.0-rc.14", assets: [] },
  ];
  assert.equal(decodeReleases(list, "1.0.0-rc.12")?.version, "1.0.0-rc.13");
  assert.equal(decodeReleases(list, "0.9.0"), null);
});

test("action bodies carry scope exactly", async () => {
  const bodies: unknown[] = [];
  const original = globalThis.fetch;
  globalThis.fetch = (async (_url: unknown, init?: { body?: string }) => {
    bodies.push(JSON.parse(init?.body ?? "null"));
    return {
      ok: true,
      status: 200,
      json: async () => ({ ok: true, contractVersion: 1, status: fixture("status.json") }),
    };
  }) as typeof fetch;
  try {
    await setManualCap("Renderer", 80, "#7");
    await setManualCap("Renderer", 40);
    await clearManualCap("Renderer", "#7");
    await trimProcess(4311, "123");
    await trimRole("Renderer");
  } finally {
    globalThis.fetch = original;
  }
  assert.deepEqual(bodies, [
    { action: "setManualCap", role: "Renderer", capMB: 80, tag: "#7" },
    { action: "setManualCap", role: "Renderer", capMB: 40 },
    { action: "clearManualCap", role: "Renderer", tag: "#7" },
    { action: "trimProcess", pid: 4311, creation: "123" },
    { action: "trimRole", role: "Renderer" },
  ]);
  const target = decodeStatus(fixture("status.json")).memory.targets[2]!;
  assert.equal(effectiveCapMB({ ...target, roleManualCapMB: 40, tagManualCapMB: 80 }), 80);
  assert.equal(effectiveCapMB({ ...target, roleManualCapMB: 40, tagManualCapMB: null }), 40);
  assert.equal(effectiveCapMB({ ...target, roleManualCapMB: null, tagManualCapMB: null }), null);
  assert.ok(scopeKey("Renderer", "#7") !== scopeKey("Renderer", "#3"));
});
