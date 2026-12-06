export function sortJsonValue(value) {
  if (Array.isArray(value)) {
    return value.map(sortJsonValue);
  }
  if (value !== null && typeof value === "object") {
    const out = Object.create(null);
    for (const k of Object.keys(value).sort()) {
      if (value[k] !== undefined) {
        out[k] = sortJsonValue(value[k]);
      }
    }
    return out;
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
