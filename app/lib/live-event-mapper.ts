import type { CanonicalEventDto } from "@/lib/types";

/**
 * Converts a canonical LedgerEvent received from the node API into the
 * Explorer's display model. Stream-delivered events remain UNVERIFIED until
 * the Explorer has reconciled them with the ledger proof/certificate API.
 */
export function mapLiveLedgerEvent(value: unknown): CanonicalEventDto | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;

  const event = value as Record<string, unknown>;
  const eventId = typeof event.event_id === "string" ? event.event_id : "";
  const eventHash = typeof event.event_hash === "string" ? event.event_hash : "";
  const entityId = typeof event.entity_id === "string" ? event.entity_id : "";
  const actor = typeof event.actor_pubkey === "string" ? event.actor_pubkey : "";

  if (!eventId || !eventHash || !entityId) return null;

  const payload =
    event.payload && typeof event.payload === "object" && !Array.isArray(event.payload)
      ? (event.payload as Record<string, unknown>)
      : null;
  const entityKind = typeof event.entity_kind === "string" ? event.entity_kind : "entity";
  const regionId =
    (typeof payload?.region_id === "string" ? payload.region_id : null) ??
    (entityKind === "region" ? entityId : "");

  const authRatioValue = payload?.auth_ratio;
  const authRatio =
    typeof authRatioValue === "number" && Number.isFinite(authRatioValue)
      ? authRatioValue
      : null;

  return {
    sequence: typeof event.sequence === "number" ? event.sequence : Number(event.sequence ?? 0),
    event_id: eventId,
    parent_hashes: Array.isArray(event.parent_hashes)
      ? event.parent_hashes.filter((item): item is string => typeof item === "string")
      : [],
    entity_kind: entityKind,
    region_id: regionId,
    entity_id: entityId,
    operation: { type: typeof event.operation === "string" ? event.operation : "EVENT" },
    vector_before: {
      components: [],
      owner_public_key: actor,
      type_tag: "ledger-event",
      metadata: {},
    },
    vector_after: {
      components: [],
      owner_public_key: actor,
      type_tag: "ledger-event",
      metadata: {},
    },
    auth_ratio: authRatio,
    certified: false,
    verification_status: "UNVERIFIED",
    actor_public_key: actor,
    logical_clock: Number(event.logical_clock ?? 0),
    timestamp: Number(event.timestamp_ms ?? 0),
    before_hash: typeof event.before_hash === "string" ? event.before_hash : undefined,
    after_hash: typeof event.after_hash === "string" ? event.after_hash : undefined,
    payload_hash: typeof event.payload_hash === "string" ? event.payload_hash : "",
    event_hash: eventHash,
    signature: typeof payload?.signature === "string" ? payload.signature : null,
    payload,
  };
}
