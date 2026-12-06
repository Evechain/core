function validateCanonicalNumber(value: number): number {
  if (!Number.isFinite(value)) {
    throw new TypeError("Canonical JSON does not allow non-finite numbers");
  }
  if (Number.isInteger(value) && !Number.isSafeInteger(value)) {
    throw new RangeError(
      "Canonical JSON integer exceeds JavaScript's safe-integer range; use a lossless integer-capable SDK",
    );
  }
  return value;
}

export function sortJsonValue(value: unknown): unknown {
  if (Array.isArray(value)) {
    return Array.from(value, sortJsonValue);
  }
  if (value !== null && typeof value === "object") {
    const record = value as Record<string, unknown>;
    const out = Object.create(null) as Record<string, unknown>;
    for (const key of Object.keys(record).sort()) {
      const child = sortJsonValue(record[key]);
      if (child !== undefined) {
        Object.defineProperty(out, key, {
          value: child,
          enumerable: true,
          configurable: true,
          writable: true,
        });
      }
    }
    return out;
  }
  if (typeof value === "number") {
    return validateCanonicalNumber(value);
  }
  return value;
}

function stringifyCanonicalValue(
  value: unknown,
  arrayElement = false,
): string | undefined {
  if (value === null) {
    return "null";
  }
  if (typeof value === "number") {
    return JSON.stringify(validateCanonicalNumber(value));
  }
  if (
    value === undefined ||
    typeof value === "function" ||
    typeof value === "symbol"
  ) {
    return arrayElement ? "null" : undefined;
  }
  if (Array.isArray(value)) {
    const items = Array.from(
      value,
      (item) => stringifyCanonicalValue(item, true) ?? "null",
    );
    return `[${items.join(",")}]`;
  }
  if (typeof value === "object") {
    const record = value as Record<string, unknown>;
    const members: string[] = [];
    for (const key of Object.keys(record).sort()) {
      const serialized = stringifyCanonicalValue(record[key]);
      if (serialized !== undefined) {
        members.push(`${JSON.stringify(key)}:${serialized}`);
      }
    }
    return `{${members.join(",")}}`;
  }
  return JSON.stringify(value);
}

export function canonicalJsonString(value: unknown): string {
  return stringifyCanonicalValue(value) as string;
}

export function canonicalJsonBytes(value: unknown): Uint8Array {
  return new TextEncoder().encode(canonicalJsonString(value));
}
