// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap, type components } from "@console/api";
import { get } from "../../lib/query";
export { ApiError, assertSettingsChangeStepUp } from "@console/api";

/** The tenant settings in force; screens read `approval.policy.<class>` and `display.experience` from it. */
export const settingsQuery = { ...get("/api/v1/settings"), staleTime: 5 * 60_000 };

/** Effective settings evaluated at a specific legal entity, workplace, department, or person scope (`GET /api/v1/settings?entity=`). */
export const settingsForEntityQuery = (entityId?: string | null) =>
  entityId
    ? { ...get("/api/v1/settings", { params: { query: { entity: entityId } } }), retry: false }
    : settingsQuery;

/** Dry-run change preview returning `SettingChangePlan` (direction, step-up, delay, descendant overrides, people reach). */
export const planSetting = (key: string, body: components["schemas"]["SettingChangeRequest"]) =>
  unwrap(api.POST("/api/v1/settings/{key}", { params: { path: { key }, query: { dry_run: true } }, body })) as Promise<components["schemas"]["SettingChangePlan"]>;

export const changeSetting = (key: string, body: components["schemas"]["SettingChangeRequest"], request: string) =>
  unwrap(api.POST("/api/v1/settings/{key}", { params: { path: { key } }, headers: { "Idempotency-Key": request }, body })) as Promise<components["schemas"]["SettingChange"]>;

/** Takes back a change that has not started yet. */
export const cancelPlannedSetting = (key: string, id: string) =>
  unwrap(api.POST("/api/v1/settings/{key}/planned/{id}/cancel", { params: { path: { key, id } } }));

/** What was stored for the key at a scope, those above it and the tenant; 403 for a reader who may not change it there. */
export const settingHistoryQuery = (key: string, entityId?: string | null) =>
  ({ ...get("/api/v1/settings/{key}/history", { params: { path: { key }, ...(entityId ? { query: { entity: entityId } } : {}) } }), retry: false });

export const addReasonCode = (body: components["schemas"]["ReasonCodeAddRequest"]) =>
  unwrap(api.POST("/api/v1/reason-codes", { body }));

export const updateReasonCode = (domain: string, code: string, body: components["schemas"]["ReasonCodeUpdateRequest"]) =>
  unwrap(api.PATCH("/api/v1/reason-codes/{domain}/{code}", { params: { path: { domain, code } }, body }));

export const overtimeAttestationsQuery = (scopeEntityId?: string | null) =>
  ({
    ...get(
      "/api/v1/settings/overtime-attestations",
      scopeEntityId ? { params: { query: { scope_entity_id: scopeEntityId } } } : undefined,
    ),
    retry: false,
  });

export const recordOvertimeAttestation = (body: components["schemas"]["CreateOvertimeAttestationRequest"]) =>
  unwrap(api.POST("/api/v1/settings/overtime-attestations", { body }));
