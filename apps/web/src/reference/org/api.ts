import { api, ApiError, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import type { ReorderRequest, SetupOp } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { get, type PathPrefix } from "../../lib/query";
import { landed } from "../../lib/react/landed";
import { REFUSED_BEFORE_WRITE } from "../../lib/react/command";
import { todayKst } from "../../lib/pure/today";
import { isDate } from "../../ui/date/days";

export const regionsQuery = get("/api/v1/regions");
export const branchesQuery = get("/api/v1/branches");
export { unitsQuery } from "./api/reads";

/** The server decides whether a department is deleted or dissolved. */
export const unitEndQuery = (id: string) => get("/api/v1/org-structure/units/{orgUnitId}/end-options", { params: { path: { orgUnitId: id } } });
export const unitMembersQuery = (orgUnitId: string) => get("/api/v1/org-structure/units/{orgUnitId}/members", { params: { path: { orgUnitId } } });

/** Every org read: the structure and its change proposals (what an org command may change). */
export const ORG_READS: PathPrefix[] = ["/api/v1/regions", "/api/v1/branches", "/api/v1/org-units", "/api/v1/org-changes"];

/** Every read a structure command may change: the tree, units, entities and workplaces, setup, changes and people. */
export const STRUCTURE_READS: PathPrefix[] = ["/api/v1/org-structure", "/api/v1/org-units", "/api/v1/branches", "/api/v1/legal-entities", "/api/v1/workplaces", "/api/v1/onboarding", "/api/v1/org-changes", "/api/v1/employees"];
/** Where a setup removal is: exactly one of the three. */
type RemovedPlace = { org_unit_id: string } | { workplace_id: string } | { legal_entity_id: string };
export type SetupRemovalPeople = components["schemas"]["SetupRemovalPeople"];
/** Who removing a place during setup touches: the count the removal sends back, and what cancelling them would ask. */
export const setupRemovalQuery = (at: RemovedPlace) => get("/api/v1/employees/setup-removals", { params: { query: at } });
/** Removes a department, workplace or legal entity with its people during setup, in one transaction. */
export const removePlace = (body: components["schemas"]["SetupRemovalRequest"]) => unwrap(api.POST("/api/v1/employees/setup-removals", { body }));
/** Applies setup department ops in one transaction (at once, during setup); the receipt's batch_id undoes them all. */
export const applySetup = (key: string, ops: SetupOp[], effectiveDate?: string) => unwrap(api.POST("/api/v1/org-structure/batches", { params: { header: { "Idempotency-Key": key } }, body: { ops, effective_date: effectiveDate } }));
/** A setup change dated before today: its day for the batch and a receipt naming it. Today sends no day (the server's today). */
export const setupDated = (message: string, day: string) =>
  day < todayKst() ? { effectiveDate: day, message: t("orgUnit.gov.datedReceipt", { message, date: fmtDate(day) }) } : { effectiveDate: undefined, message };
/** Sets the order of a parent's children (a legal entity's workplaces, a workplace's or department's departments): every current child once. */
export const reorder = (key: string, body: ReorderRequest) => unwrap(api.PUT("/api/v1/org-structure/order", { params: { header: { "Idempotency-Key": key } }, body }));

export const defaultEffectiveDate = (today: string, asOf?: string): string => {
  const q = asOf;
  return q && isDate(q) && q > today ? q : today;
};

/** Setup applies at once, so it takes today or an earlier day; after go-live a change waits for today or later. */
export const dayAllowed = (setup: boolean, today: string, value: string) => isDate(value) && (setup ? value <= today : value >= today);

export type InlineUnitValues ={ effectiveDate: string; reason: string; submit: boolean };
export type InlineUnitSpec = InlineUnitValues & (
  | { kind: "create"; parentUnitId: string; name: string; onDone?: (unitIds: string[]) => void }
  | { kind: "rename"; orgUnitId: string; fromName: string; name: string; onDone?: () => void });

/** A written note stays separate from the title; otherwise the API change kind is the reason code. */
export function inlineUnitBody(spec: InlineUnitSpec): components["schemas"]["CreateOrgChangeRequest"] {
  const title = spec.kind === "create" ? t("orgChange.title.create", { name: spec.name }) : t("orgChange.title.rename", { from: spec.fromName, to: spec.name });
  const body: components["schemas"]["CreateOrgChangeRequest"] = spec.kind === "create"
    ? { kind: "NEW", target: { kind: "ORG_UNIT", ref: spec.parentUnitId, label: spec.name }, proposal: [{ op: "CREATE_ORG_UNIT", kind: "DEPARTMENT", parentId: spec.parentUnitId, name: spec.name }], effectiveDate: spec.effectiveDate, reason: spec.reason.trim() }
    : { kind: "REORG", target: { kind: "ORG_UNIT", ref: spec.orgUnitId, label: title }, proposal: [{ op: "RENAME_ORG_UNIT", orgUnitId: spec.orgUnitId, name: spec.name }], effectiveDate: spec.effectiveDate, reason: spec.reason.trim() };
  return { ...body, reason: body.reason || body.kind };
}

export const changeReceipt = (status: string, title: string, code: string, date: string) =>
  t(status === "IN_APPROVAL" ? "orgChange.receipt.routedChart" : status === "APPROVED" ? "orgChange.receipt.scheduled" : "orgChange.receipt.applied", { title, code, date: fmtDate(date) });

type S = components["schemas"];
const once = (key: string) => ({ "Idempotency-Key": key });
const at = (id: string) => ({ path: { id } });

/** Drafts any org change in one write: its ops, date and reason together. */
export const draftChange = (key: string, body: S["CreateOrgChangeRequest"]) => unwrap(api.POST("/api/v1/org-changes", { params: { header: once(key) }, body }));
/** Sets a draft's date and reason (the region and branch drafting URLs take neither). */
export const dateDraft = (id: string, body: { effectiveDate: string; reason: string }) => unwrap(api.PATCH("/api/v1/org-changes/{id}", { params: at(id), body }));
type AccessChoices = S["ChooseOrgChangeAccessMovesRequest"];
/** What becomes of the access on the departments a change closes. */
export const chooseAccess = (id: string, body: AccessChoices) => unwrap(api.PUT("/api/v1/org-changes/{id}/access-moves", { params: at(id), body }));
export const readChange = (id: string) => api.GET("/api/v1/org-changes/{id}", { params: at(id) });
/** Refusals of a submission whose drafter has yet to read what the check found. */
export const UNREAD = ["org_change.refuse.check_changed", "org_change.refuse.warning_unacknowledged"];
/** What a check only informs of: it stops nothing, so the receipt says it. */
const INFORMS = ["OTHER_OPEN_CHANGE", "CHECKED_IN_PART"];
export const informs = (d: Pick<S["OrgChangeDetail"], "preflight">) => d.preflight?.warnings.filter((x) => INFORMS.includes(x.code)) ?? [];
/**
 * Submits a draft whose check nobody has seen. What needs a decision is read on the draft's page first: "unsent" with
 * something that blocks it, "unread" with a warning. "busy": other work kept it from being checked or sent, and the draft
 * is there to be sent again. Submit takes no Idempotency-Key, so after a lost response or a 409 the change itself says
 * whether it already went.
 */
export async function submitDraft(id: string): Promise<"sent" | "unsent" | "unread" | "busy"> {
  try {
    const { preflight: check } = await unwrap(api.POST("/api/v1/org-changes/{id}/preflight", { params: at(id) }));
    if (check?.blockers.length) return "unsent";
    if (!check || check.warnings.some((x) => !INFORMS.includes(x.code))) return "unread";
    await landed(
      () => unwrap(api.POST("/api/v1/org-changes/{id}/submit", { params: at(id), body: { receipt: check.receipt ?? "", acknowledged: [] } })),
      () => readChange(id),
      (d) => d.status !== "DRAFT" && d.status !== "PRECHECKED" && d.status !== "RETURNED",
    );
    return "sent";
  } catch (e) {
    if (e instanceof ApiError && e.code === "preflight_blocked") return "unsent";
    if (e instanceof ApiError && UNREAD.includes(e.code)) return "unread";
    if (e instanceof ApiError && REFUSED_BEFORE_WRITE.has(e.code)) return "busy";
    throw e;
  }
}
/** What the page of a draft that stayed a draft is told on arrival. */
export const STAYED = { saved: { done: "drafted" }, unsent: { done: "drafted", unsent: true }, unread: { done: "unread" }, busy: { done: "busy" }, access: { done: "access" } } as const;

/**
 * One proposal for a structure change after go-live: drafted with its ops, date and reason, then submitted unless
 * only saved. Stopped by its check, the draft stays and its record says why.
 */
export async function governed(key: string, body: S["CreateOrgChangeRequest"], submit: boolean, access?: AccessChoices) {
  const draft = await draftChange(key, body);
  // Refused, the draft stays with that access undecided: it is chosen, and the refusal read, on its page.
  const kept = !access || (await chooseAccess(draft.id, access).then(() => true, () => false));
  const sent = !kept ? ("access" as const) : submit ? await submitDraft(draft.id) : ("saved" as const);
  const result = sent === "sent" ? await unwrap(readChange(draft.id)) : draft;
  return { id: draft.id, code: draft.code, sent, select: result.created_unit_ids?.[0], status: result.status, found: informs(result) };
}
