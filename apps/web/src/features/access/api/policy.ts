// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, assertPasskey, unwrap, type components } from "@console/api";
import { get, type PathPrefix } from "../../../lib/query";

export type AccessReviewItem = components["schemas"]["AccessReviewItem"];
type AccessReviewDecisionInput = components["schemas"]["AccessReviewDecisionInput"];

export type PolicyNoCodeBlocks = components["schemas"]["PolicyNoCodeBlocks"];
type PolicyNoCodeCondition = components["schemas"]["PolicyNoCodeCondition"];
type PolicyCreateDraftRequest = components["schemas"]["PolicyCreateDraftRequest"];
type PolicyUpdateDraftRequest = components["schemas"]["PolicyUpdateDraftRequest"];
type PolicySubmitRequest = components["schemas"]["PolicySubmitRequest"];
type PolicyReviewRequest = components["schemas"]["PolicyReviewRequest"];
export type PolicySimulationOutcome = components["schemas"]["SimulationOutcome"];

export const DENY_SIMULATION_OUTCOME: PolicySimulationOutcome = { effect: "deny", determining_policies: [], errors: [], reason: "" };

export type PolicyCatalogEntry = {
  id: string;
  stable_key: string;
  title: string;
  effect: string;
  status: string;
  source: string;
  validation_status: string;
  updated_at: string;
};

export type PolicyDraftRecord = {
  id: string;
  draft_key: string;
  title: string;
  normalized_row: PolicyNoCodeBlocks | null;
  generated_policy_text: string;
  validation_status: string;
  validation_errors: string[];
  review_status: string;
  reviewer_id: string | null;
  created_by: string;
  updated_by?: string;
  current_user_contributed?: boolean;
  created_at: string;
  updated_at: string;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function readString(obj: Record<string, unknown>, key: string): string {
  const val = obj[key];
  return typeof val === "string" ? val : "";
}

function readNullableString(obj: Record<string, unknown>, key: string): string | null {
  const val = obj[key];
  return typeof val === "string" ? val : null;
}

function readStringArray(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];
}

function parseNoCodeCondition(raw: unknown): PolicyNoCodeCondition | null {
  if (!isRecord(raw)) return null;
  const attr = readString(raw, "attr");
  const op = raw.op;
  if (!attr || (op !== "eq" && op !== "ne" && op !== "contains")) return null;
  if (!isRecord(raw.value)) return null;
  const { kind, value } = raw.value;
  if (kind === "bool" ? typeof value !== "boolean"
    : (kind !== "literal" && kind !== "subject_attr") || typeof value !== "string") return null;
  return { attr, op, value: raw.value };
}

function parseNoCodeBlocks(raw: unknown): PolicyNoCodeBlocks | null {
  if (!isRecord(raw)) return null;
  const effect = raw.effect;
  const action = readString(raw, "action");
  const resourceType = readString(raw, "resource_type");
  if ((effect !== "permit" && effect !== "forbid") || !action || !resourceType) return null;
  // Dropping a predicate could widen a permit on the next edit.
  if (!Array.isArray(raw.conditions)) return null;
  const conditions = raw.conditions.map(parseNoCodeCondition);
  if (!conditions.every(item => item !== null)) return null;
  return { effect, action, resource_type: resourceType, conditions };
}

export function parseCatalogEntry(raw: Record<string, unknown>): PolicyCatalogEntry {
  return {
    id: readString(raw, "id"),
    stable_key: readString(raw, "stable_key"),
    title: readString(raw, "title"),
    effect: readString(raw, "effect"),
    status: readString(raw, "status"),
    source: readString(raw, "source"),
    validation_status: readString(raw, "validation_status"),
    updated_at: readString(raw, "updated_at"),
  };
}

export function parseDraftRecord(raw: Record<string, unknown>): PolicyDraftRecord {
  return {
    id: readString(raw, "id"),
    draft_key: readString(raw, "draft_key"),
    title: readString(raw, "title"),
    normalized_row: parseNoCodeBlocks(raw.normalized_row),
    generated_policy_text: readString(raw, "generated_policy_text"),
    validation_status: readString(raw, "validation_status"),
    validation_errors: readStringArray(raw.validation_errors),
    review_status: readString(raw, "review_status"),
    reviewer_id: readNullableString(raw, "reviewer_id"),
    created_by: readString(raw, "created_by"),
    updated_by: readString(raw, "updated_by"),
    current_user_contributed: raw.current_user_contributed === true,
    created_at: readString(raw, "created_at"),
    updated_at: readString(raw, "updated_at"),
  };
}

export function parseSimulationOutcome(raw: unknown): PolicySimulationOutcome {
  if (!isRecord(raw)) {
    return { effect: "deny", determining_policies: [], errors: [], reason: "" };
  }
  return {
    effect: raw.effect === "allow" ? "allow" : "deny",
    determining_policies: readStringArray(raw.determining_policies),
    errors: readStringArray(raw.errors),
    reason: readString(raw, "reason"),
  };
}

export const POLICY_READS: readonly PathPrefix[] = ["/api/v1/policy"];
export const ACCESS_REVIEW_READS: readonly PathPrefix[] = ["/api/v1/access/reviews", "/api/v1/access/grants"];

export const accessReviewsQuery = {
  ...get("/api/v1/access/reviews"),
  refetchOnMount: "always" as const,
};

export const accessReviewDetailQuery = (period: string) => ({
  ...get("/api/v1/access/reviews/{period}", { params: { path: { period } } }),
  refetchOnMount: "always" as const,
});

export const startAccessReview = (period: string, key: string) =>
  unwrap(
    api.POST("/api/v1/access/reviews/{period}/start", {
      params: { path: { period }, header: { "Idempotency-Key": key } },
    }),
  );

export const recordAccessReviewDecision = (
  period: string,
  body: AccessReviewDecisionInput,
  key: string,
) =>
  unwrap(
    api.POST("/api/v1/access/reviews/{period}/decisions", {
      params: { path: { period }, header: { "Idempotency-Key": key } },
      body,
    }),
  );

export const completeAccessReview = async (period: string, key: string) =>
  unwrap(
    api.POST("/api/v1/access/reviews/{period}/complete", {
      params: { path: { period }, header: { "Idempotency-Key": key } },
      body: { step_up: await assertPasskey() },
    }),
  );

export const exportAccessReviewCsv = async (period: string): Promise<string> => {
  const res = await api.GET("/api/v1/access/reviews/{period}/export.csv", {
    params: { path: { period }, query: { export_purpose: "PERIODIC_ACCESS_REVIEW" } },
    parseAs: "text",
  });
  if (res.error || typeof res.data !== "string") {
    throw new Error("CSV export failed");
  }
  return res.data;
};

export const policyCatalogQuery = {
  ...get("/api/v1/policy/catalog"),
  queryFn: async (): Promise<PolicyCatalogEntry[]> =>
    (await unwrap(api.GET("/api/v1/policy/catalog"))).map(parseCatalogEntry),
};

export const policyDraftsQuery = {
  ...get("/api/v1/policy/drafts"),
  queryFn: async (): Promise<PolicyDraftRecord[]> =>
    (await unwrap(api.GET("/api/v1/policy/drafts"))).map(parseDraftRecord),
  refetchOnMount: "always" as const,
};

export const policyDraftQuery = (draftId: string) => ({
  ...get("/api/v1/policy/drafts/{draft_id}", { params: { path: { draft_id: draftId } } }),
  queryFn: async (): Promise<PolicyDraftRecord> =>
    parseDraftRecord(
      await unwrap(
        api.GET("/api/v1/policy/drafts/{draft_id}", { params: { path: { draft_id: draftId } } }),
      ),
    ),
});

export const policyDecisionsQuery = get("/api/v1/policy/decisions");

export const policyAuditEventsQuery = get("/api/v1/policy/audit-events", { params: { query: { limit: 50 } } });

export const createPolicyDraft = async (body: PolicyCreateDraftRequest): Promise<PolicyDraftRecord> =>
  parseDraftRecord(await unwrap(api.POST("/api/v1/policy/drafts", { body })));

export const updatePolicyDraft = async (
  draftId: string,
  body: PolicyUpdateDraftRequest,
): Promise<PolicyDraftRecord> =>
  parseDraftRecord(
    await unwrap(
      api.PUT("/api/v1/policy/drafts/{draft_id}", {
        params: { path: { draft_id: draftId } },
        body,
      }),
    ),
  );

export const validatePolicyDraft = async (draftId: string): Promise<PolicyDraftRecord> =>
  parseDraftRecord(
    await unwrap(
      api.POST("/api/v1/policy/drafts/{draft_id}/validate", {
        params: { path: { draft_id: draftId } },
      }),
    ),
  );

/** An API from before the version check ignores the body and submits the draft as it stands. */
export const submitPolicyDraft = async (draftId: string, body: PolicySubmitRequest): Promise<PolicyDraftRecord> =>
  parseDraftRecord(
    await unwrap(
      api.POST("/api/v1/policy/drafts/{draft_id}/submit", {
        params: { path: { draft_id: draftId } },
        body,
      }),
    ),
  );

export const reviewPolicyDraft = async (
  draftId: string,
  body: PolicyReviewRequest,
): Promise<PolicyDraftRecord> =>
  parseDraftRecord(
    await unwrap(
      api.POST("/api/v1/policy/drafts/{draft_id}/review", {
        params: { path: { draft_id: draftId } },
        body,
      }),
    ),
  );

export const simulatePolicyDecision = async (body: {
  subject: { user_id: string; org: string; roles: string[]; clearance_keys?: string[] };
  action: string;
  resource: Omit<components["schemas"]["PolicySimResource"], "org">;
  include_draft_id?: string | null;
}) => {
  const payload: components["schemas"]["PolicySimulateRequest"] = {
    request: {
      subject: { ...body.subject, clearance_keys: body.subject.clearance_keys ?? [] },
      action: body.action,
      resource: { ...body.resource, org: body.subject.org },
    },
    ...(body.include_draft_id ? { include_draft_id: body.include_draft_id } : {}),
  };
  const res = await unwrap(api.POST("/api/v1/policy/simulate", { body: payload }));
  const baseline = res.outcome && res.current_outcome && res.draft_updated_at
    ? { current: parseSimulationOutcome(res.current_outcome), version: res.draft_updated_at } : null;
  return { outcome: parseSimulationOutcome(res.outcome), baseline };
};

export const authorizePolicyPoint = async (body: {
  user_id: string;
  org: string;
  roles: string[];
  action: string;
  resource_type: string;
  resource_id: string;
}): Promise<{ outcome: PolicySimulationOutcome }> => {
  const payload: components["schemas"]["PolicyAuthorizeRequest"] = {
    request: {
      subject: {
        user_id: body.user_id,
        org: body.org,
        roles: body.roles,
        clearance_keys: [],
      },
      action: body.action,
      resource: {
        org: body.org,
        resource_type: body.resource_type,
        resource_id: body.resource_id,
      },
    },
  };
  const res = await unwrap(api.POST("/api/v1/policy/authorize", { body: payload }));
  return { outcome: parseSimulationOutcome(res.outcome) };
};

export const authorizePolicyBulk = async (body: {
  user_id: string;
  org: string;
  roles: string[];
  resource_type: string;
  resource_id: string;
  actions: string[];
}): Promise<components["schemas"]["BulkDecisionResponse"]> =>
  unwrap(
    api.POST("/api/v1/policy/authorize/bulk", {
      body: {
        subject: {
          user_id: body.user_id,
          org: body.org,
          roles: body.roles,
          clearance_keys: [],
        },
        checks: body.actions.map((action) => ({
          action,
          resource: {
            org: body.org,
            resource_type: body.resource_type,
            resource_id: body.resource_id,
          },
        })),
      },
    }),
  );
