export function sortJsonValue(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(sortJsonValue);
  }
  if (value !== null && typeof value === "object") {
    const record = value as Record<string, unknown>;
    const entries: Array<[string, unknown]> = Object.keys(record)
      .sort()
      .filter((key) => record[key] !== undefined)
      .map((key): [string, unknown] => [key, sortJsonValue(record[key])]);
    // Object.fromEntries defines own data properties; unlike assignment to
    // an ordinary object, "__proto__" cannot invoke a prototype setter.
    return Object.fromEntries(entries);
  }
  if (typeof value === "number") {
    if (!Number.isFinite(value)) {
      throw new TypeError("Canonical JSON does not allow non-finite numbers");
    }
    if (Number.isInteger(value) && !Number.isSafeInteger(value)) {
      throw new RangeError("Canonical JSON integer exceeds JavaScript's safe-integer range; use a lossless integer-capable SDK");
    }
  }
  return value;
}

export function canonicalJsonString(value: unknown): string {
  return JSON.stringify(sortJsonValue(value));
}

export function canonicalJsonBytes(value: unknown): Uint8Array {
  return new TextEncoder().encode(canonicalJsonString(value));
}
