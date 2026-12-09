// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap, type components, type paths } from "@console/api";
import { STALE_TIME_MS } from "../../lib/freshness";
import { get, read } from "../../lib/query";

export { ApiError };

type AuditLogQuery = NonNullable<paths["/api/audit"]["get"]["parameters"]["query"]>;
type AuditLogResponse = paths["/api/audit"]["get"]["responses"][200]["content"]["application/json"];
export type AuditRecord = AuditLogResponse["items"][number];
type _AuditAttestation = paths["/api/v1/audit/attestation"]["get"]["responses"][200]["content"]["application/json"];

export const auditLogQuery = (params: AuditLogQuery) => ({
  ...get("/api/audit", { params: { query: params } }),
  staleTime: STALE_TIME_MS,
});

export const auditAttestationQuery = {
  ...read("/api/v1/audit/attestation", async () => {
    try {
      return await unwrap(api.GET("/api/v1/audit/attestation", {}));
    } catch (error) {
      if (error instanceof ApiError && error.status === 403) return null;
      throw error;
    }
  }),
  staleTime: STALE_TIME_MS,
  retry: false as const,
};


type EvidenceQuery = NonNullable<paths["/api/v1/evidence/objects"]["get"]["parameters"]["query"]>;
export type EvidenceHold = components["schemas"]["LegalHoldRecordView"];
export type EvidenceHoldRequest = components["schemas"]["EvidenceHoldRequest"];
export const evidenceQuery = (query: EvidenceQuery) => get("/api/v1/evidence/objects", { params: { query } });
export const evidenceRecordQuery = (id: string) => get("/api/v1/evidence/objects/{id}", { params: { path: { id } } });
export const evidenceVerificationQuery = (id: string) => ({
  ...read("/api/v1/evidence/objects/{id}/verify", () => unwrap(api.POST("/api/v1/evidence/objects/{id}/verify", { params: { path: { id } } })), { path: { id } }),
  enabled: false, retry: false, gcTime: 0,
});
export const changeEvidenceHold = (id: string, body: EvidenceHoldRequest, key: string) =>
  unwrap(api.POST("/api/v1/evidence/objects/{id}/hold", { params: { path: { id } }, body, headers: { "idempotency-key": key } }));

export type Finding = components["schemas"]["GovernanceFinding"];
export type Triage = components["schemas"]["TriageFindingRequest"];
export const findingsPath = "/api/v1/integrity/findings";
export const findingsQuery = get(findingsPath);
export const triageFinding = (id: string, body: Triage, key: string) =>
  unwrap(api.POST("/api/v1/integrity/findings/{id}/triage", {
    params: { path: { id } }, headers: { "Idempotency-Key": key }, body,
  }));

export type Lifecycle = components["schemas"]["ObjectLifecycle"];
type LifecycleTarget = { objectType: string; objectId: string };
type HoldUpdate = components["schemas"]["SetLifecycleHoldRequest"];
type Transition = components["schemas"]["TransitionLifecycleRequest"];
export const lifecyclePath = "/api/v1/lifecycles/{objectType}/{objectId}";
export const lifecycleQuery = (path: LifecycleTarget) => get(lifecyclePath, { params: { path } });
export const changeLifecycleHold = (path: LifecycleTarget, body: HoldUpdate, key: string) =>
  unwrap(api.POST("/api/v1/lifecycles/{objectType}/{objectId}/hold", { params: { path }, headers: { "Idempotency-Key": key }, body }));
export const transitionLifecycle = (path: LifecycleTarget, body: Transition, key: string) =>
  unwrap(api.POST("/api/v1/lifecycles/{objectType}/{objectId}/transition", { params: { path }, headers: { "Idempotency-Key": key }, body }));
export type ConsentEvent = components["schemas"]["LocationConsentLedgerEntry"];
type ConsentFilter = NonNullable<paths["/api/v1/location-consents/ledger"]["get"]["parameters"]["query"]>;
export const consentLedgerQuery = (query: ConsentFilter) => get("/api/v1/location-consents/ledger", { params: { query } });
export const consentLedgerCsv = (query: ConsentFilter) => unwrap(api.GET("/api/v1/location-consents/ledger.csv", { params: { query }, parseAs: "blob" }));

export type StreamKind = components["schemas"]["AuditStreamReadKind"];
export type StreamRecord = components["schemas"]["AuditStreamRecord"];
export const restrictedStreamQuery = (kind: StreamKind, offset: number, limit: number) => ({
  ...get(kind === "events" ? "/api/v1/audit-streams/ceo-covert/events" : "/api/v1/audit-streams/ceo-covert/access-events", { params: { query: { offset, limit } } }),
  // Every fetch records an access: only choosing a stream or page reads it, never the live stream.
  meta: { audited: true },
  gcTime: 0,
  staleTime: 0,
  retry: false,
  refetchOnWindowFocus: false,
  refetchOnReconnect: false,
});

const timestampedEvidencePath = "/api/v1/evidence/objects/timestamped";
export const timestampedEvidenceCapability = get(timestampedEvidencePath);
export const uploadTimestampedEvidence = (body: components["schemas"]["TimestampedEvidenceUpload"], key: string) =>
  unwrap(api.POST(timestampedEvidencePath, { params: { header: { "Idempotency-Key": key } }, body }));

export type AuditExportFormat = "csv" | "jsonl";
export type AuditExportParams = {
  format: AuditExportFormat;
  target_type?: string;
  target_id?: string;
  actor?: string;
  trace_id?: string;
  from?: string;
  to?: string;
  cursor?: string;
  limit?: number;
};

export type AuditExportResult = {
  blob: Blob;
  nextCursor: string | null;
  count: number;
  filename: string;
};

export function buildAuditExportQuery(params: AuditExportParams): Record<string, string | number> {
  const query: Record<string, string | number> = { format: params.format };
  if (params.target_type) query.target_type = params.target_type;
  if (params.target_id) query.target_id = params.target_id;
  if (params.actor) query.actor = params.actor;
  if (params.trace_id) query.trace_id = params.trace_id;
  if (params.from) query.from = params.from;
  if (params.to) query.to = params.to;
  if (params.cursor) query.cursor = params.cursor;
  if (params.limit !== undefined) query.limit = params.limit;
  return query;
}

export function parseAuditExportHeaders(
  headers: Headers,
  format: AuditExportFormat,
): Omit<AuditExportResult, "blob"> {
  const rawNext = headers.get("x-next-cursor")?.trim() ?? "";
  const rawCount = Number.parseInt(headers.get("x-export-count") ?? "0", 10);
  const disposition = headers.get("content-disposition") ?? "";
  const match = disposition.match(/filename="([^"]+)"/);
  return {
    nextCursor: rawNext || null,
    count: Number.isFinite(rawCount) && rawCount >= 0 ? rawCount : 0,
    filename: match?.[1] ?? `audit-export.${format}`,
  };
}

/** Cursor-paginated SIEM export of audit events preserving active filters; server records an audit.export event. */
export async function exportAuditLog(params: AuditExportParams): Promise<AuditExportResult> {
  const res = await api.GET("/api/v1/audit/export", {
    params: { query: buildAuditExportQuery(params) as paths["/api/v1/audit/export"]["get"]["parameters"]["query"] },
    parseAs: "blob",
  });
  const blob = await unwrap(Promise.resolve(res as { data?: Blob; error?: unknown; response: Response }));
  return {
    blob,
    ...parseAuditExportHeaders(res.response.headers, params.format),
  };
}
