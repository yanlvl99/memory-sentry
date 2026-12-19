// Minimal Node typings for the test file, so the app needs no @types/node.
declare module "node:assert/strict" {
  const assert: {
    equal(actual: unknown, expected: unknown): void;
    deepEqual(actual: unknown, expected: unknown): void;
    match(actual: string, expected: RegExp): void;
    ok(value: unknown): void;
    throws(fn: () => unknown, check: (err: unknown) => boolean): void;
  };
  export default assert;
}
declare module "node:fs" {
  export function readFileSync(path: string, encoding: string): string;
}
declare module "node:path" {
  export function join(...parts: string[]): string;
}
declare module "node:test" {
  export default function test(name: string, fn: () => void): void;
}
declare const process: { cwd(): string };
