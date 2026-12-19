// Decoder tests against the fixtures shared with the Rust contract test.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import {
  ApiError,
  decodeActionResponse,
  decodeConfigResponse,
  decodeError,
  decodeStatus,
} from "../src/contract";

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
  assert.equal(status.spotify.windowState, "minimized");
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

test("malformed fields fail closed with the field path", () => {
  const payload = JSON.parse(JSON.stringify(fixture("status.json"))) as {
    memory: { targets: Record<string, unknown>[] };
  };
  payload.memory.targets[0]!["role"] = "Nope";
  assert.throws(
    () => decodeStatus(payload),
    (err: unknown) =>
      err instanceof ApiError && err.kind === "decode" && err.message.includes("targets[0].role"),
  );
});

test("unknown fields and unknown error codes are tolerated", () => {
  const payload = fixture("status.json") as Record<string, unknown>;
  assert.equal(decodeStatus({ ...payload, futureField: 1 }).config.enabled, true);
  assert.equal(decodeError({ error: "x", errorCode: "future" }, 500).code, "unknown");
});
