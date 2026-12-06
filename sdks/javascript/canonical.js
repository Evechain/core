export function sortJsonValue(value) {
  if (Array.isArray(value)) {
    return value.map(sortJsonValue);
  }
  if (value !== null && typeof value === "object") {
    const entries = Object.keys(value)
      .sort()
      .filter((key) => value[key] !== undefined)
      .map((key) => [key, sortJsonValue(value[key])]);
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

export function canonicalJsonString(value) {
  return JSON.stringify(sortJsonValue(value));
}

export function canonicalJsonBytes(value) {
  return new TextEncoder().encode(canonicalJsonString(value));
}
