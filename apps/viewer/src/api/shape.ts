// The shape checks the wire parsers share: just enough to confirm a body can be
// indexed into. The types themselves come from the generated `@tektomancer` bindings.

export function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

export function isUint(v: unknown): v is number {
  return typeof v === "number" && Number.isInteger(v) && v >= 0;
}

/** Whether `v` is an `[x, y]` pair of integers. */
export function isIntPair(v: unknown): boolean {
  return Array.isArray(v) && v.length === 2 && v.every((n) => Number.isInteger(n));
}

/** Rejects a body, naming what it was and why. */
export function fail(what: string, why: string): never {
  throw new Error(`${what}: ${why}`);
}
