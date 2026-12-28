// Legal entities and their workplaces as other slices read them (registration, import, the employee record),
// and the setup checklist (whose phase says whether setup-only actions apply).
import { api, unwrap, type components } from "@console/api";
import type { AllPaths } from "@console/api/pending";
import { get } from "../../lib/query";
import { entitiesRef } from "./api/reads";
export { entitiesRef, assignmentsRef } from "./api/reads";

/**
 * One intent saved in several writes: each write gets its own key, derived from the intent's, so a retry after a
 * lost response replays every step instead of reusing one key for different requests (409 idempotency_key_reused).
 */
export const stepKey = (key: string, step: number) => `${key.slice(0, -4)}${step.toString(16).padStart(4, "0")}`;

export type AsOf = { as_of?: string; known_at?: string };
export const entitiesAt = (query: AsOf) => query.as_of || query.known_at ? get("/api/v1/legal-entities", { params: { query } }) : entitiesRef;
export const orgStructureAt = (query: AsOf) => query.as_of || query.known_at ? get("/api/v1/org-structure", { params: { query } }) : orgStructureRef;

export const checklistRef = get("/api/v1/onboarding/checklist");
/** The workplace kind list: platform defaults, then the tenant's own. */
export const kindsRef = get("/api/v1/workplace-kinds");
/** The composed tree entity › workplace › department › team (which workplace each unit sits at). */
export const orgStructureRef = get("/api/v1/org-structure");
export const orgBatchesQuery = get("/api/v1/org-structure/batches");
export const entityBatchesQuery = get("/api/v1/entity-setup/batches");
/** The newest governed org changes, any status (the history and its scheduled banner). */
export const changesQuery = get("/api/v1/org-changes", { params: { query: { limit: 200 } } });
/** Binds an employee to a legal entity and workplace from a date; a change of entity is refused (that is a group transfer). */
export const bindAssignment = (key: string, body: AllPaths["/api/v1/employment-assignments"]["post"]["requestBody"]["content"]["application/json"]) =>
  unwrap(api.POST("/api/v1/employment-assignments", { params: { header: { "Idempotency-Key": key } }, body }));
/** Places everyone with no legal entity at one (its primary workplace unless named), each from their own hire date. */
export const assignEntity = (key: string, body: AllPaths["/api/v1/employment-assignments/assign-entity"]["post"]["requestBody"]["content"]["application/json"]) =>
  unwrap(api.POST("/api/v1/employment-assignments/assign-entity", { params: { header: { "Idempotency-Key": key } }, body }));
/** A workplace's code (unique among open workplaces; a code a closed one held comes back with the warning code_reused). */
export const setWorkplaceCode = (key: string, workplaceId: string, code: string | null) =>
  unwrap(api.PUT("/api/v1/workplaces/{workplaceId}/code", { params: { header: { "Idempotency-Key": key }, path: { workplaceId } }, body: { code } }));
/** Appoints or clears the head of an open workplace (direct in both phases, audited). */
export const setWorkplaceHead = (key: string, workplaceId: string, head_employee_id: string | null) =>
  unwrap(api.PUT("/api/v1/workplaces/{workplaceId}/head", { params: { header: { "Idempotency-Key": key }, path: { workplaceId } }, body: { head_employee_id } }));
/** Road-name address search through the server (juso.go.kr; the key stays on the server). */
export const addressSearchRef = (q: string) => get("/api/v1/ref/address-search", { params: { query: { q } } });

/** Identifier correction register and person-scoped next actions. The server projects this viewer's next actions. */
export type IdentifierCorrectionCase = components["schemas"]["IdentifierCorrectionCase"];
export const correctionRegisterQuery = (entityId?: string, offset = 0, awaiting?: "me") => get("/api/v1/entity-identifier-corrections", { params: { query: { entity_id: entityId, offset, awaiting } } });
