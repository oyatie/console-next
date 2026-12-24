import { api, ApiError, assertPasskey, session, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get, read } from "../../lib/query";
import { readChange } from "../../reference/org/api";
import { landed, LANDED } from "../../lib/react/landed";

type ChangeStatus = components["schemas"]["OrgChangeStatus"];
type Detail = components["schemas"]["OrgChangeDetail"];
type Op = components["schemas"]["OrgProposalOp"];
export const CHANGES_PAGE = 50;
/** The newest changes in any of `status` (one server query), optionally only one drafter's. */
export const changesByStatusQuery = (status: readonly ChangeStatus[], opts: { draftedBy?: string; limit?: number } = {}) =>
  get("/api/v1/org-changes", { params: { query: { status: [...status], drafted_by: opts.draftedBy, limit: opts.limit ?? 200 } } });
/** The signed-in user's id, as changes record their drafter. */
export const me = () => session.claims?.sub;
/** Statuses that still need someone to act. */
export const OPEN_CHANGE_STATUSES = ["DRAFT", "PRECHECKED", "RETURNED", "IN_APPROVAL", "APPROVED", "SETTLING"] as const satisfies readonly ChangeStatus[];

// Commands the proposal card sends. Drafting carries an Idempotency-Key (a retry replays the same draft);
// the PATCH and the submit carry none, so the card probes the record after a lost response (lib/react/landed).
type S = components["schemas"];
const at = (id: string) => ({ path: { id } });

export { draftChange, dateDraft, submitDraft, governed } from "../../reference/org/api";
/**
 * Adds one op to the end of a draft's proposal, so several edits go to approval as one change. Sends the
 * version token read before the PATCH so concurrent edits return 409 instead of silently overwriting, while
 * lost responses are still probed against the server record.
 */
export async function appendOp(id: string, op: S["OrgProposalOp"]) {
  const current = await unwrap(readChange(id));
  const before = current.proposal;
  const same = (o: S["OrgProposalOp"]) => JSON.stringify(o) === JSON.stringify(op);
  const has = (d: S["OrgChangeDetail"]) => d.proposal.filter(same).length > before.filter(same).length;
  await landed(
    () => unwrap(api.PATCH("/api/v1/org-changes/{id}", { params: at(id), body: { proposal: [...before, op], expected_version: current.version } })),
    () => readChange(id),
    has,
  );
}

/** The change list's saved views (routes/org.ts `view`): which statuses, and whose drafts. */
export const CHANGE_VIEWS = {
  open: { status: OPEN_CHANGE_STATUSES, mine: false },
  mine: { status: [], mine: true },
  approval: { status: ["IN_APPROVAL"], mine: false },
  ready: { status: ["APPROVED"], mine: false },
  done: { status: ["APPLIED", "ARCHIVED"], mine: false },
  closed: { status: ["REJECTED", "CANCELLED"], mine: false },
  all: { status: [], mine: false },
} as const satisfies Record<string, { status: readonly ChangeStatus[]; mine: boolean }>;
export type ChangeView = keyof typeof CHANGE_VIEWS;
type EffectiveRange = { effective_from?: string; effective_to?: string };
/** One page of a view; `limit: 1` reads only its count (`total`). */
export const changesViewQuery = (view: ChangeView, offset: number, limit = CHANGES_PAGE, range: EffectiveRange = {}) => {
  const v = CHANGE_VIEWS[view];
  return get("/api/v1/org-changes", {
    params: { query: { status: v.status.length ? [...v.status] : undefined, drafted_by: v.mine ? me() : undefined, offset, limit, ...range } },
  });
};

/**
 * The signed-in user's own changes, every status: Home's lanes and the list's redraft lead read this one entry.
 * the newest MY_CHANGES only; an open draft or a rejection older than that is missed until the server
 * filters "open, or rejected and not redrafted" itself (backend PEOPLE-GAPS).
 */
export const MY_CHANGES = 200;
export const myChangesQuery = (range: EffectiveRange = {}) => changesViewQuery("mine", 0, MY_CHANGES, range);

export const changeQuery = (id: string) => get("/api/v1/org-changes/{id}", { params: { path: { id } } });

const onChange = (id: string) => ({ params: { path: { id } } });
/** Every command on one change. Only create carries an Idempotency-Key today; the others are probed (lib/react/landed). */
export const changeCommands = (id: string) => ({
  preflight: () => unwrap(api.POST("/api/v1/org-changes/{id}/preflight", onChange(id))),
  /** `receipt` names the check the drafter read (empty: none), so anything it did not show stops the submission. */
  submit: (body: { receipt: string; acknowledged: string[] }) => unwrap(api.POST("/api/v1/org-changes/{id}/submit", { ...onChange(id), body })),
  cancel: (reason?: string) => unwrap(api.POST("/api/v1/org-changes/{id}/cancel", { ...onChange(id), body: { reason } })),
  effectuate: () => unwrap(api.POST("/api/v1/org-changes/{id}/effectuate", onChange(id))),
  archive: () => unwrap(api.POST("/api/v1/org-changes/{id}/archive", onChange(id))),
  edit: (body: { effectiveDate?: string; reason?: string; expected_version?: string }) => unwrap(api.PATCH("/api/v1/org-changes/{id}", { ...onChange(id), body })),
  decide: (stepId: string, decision: "APPROVED" | "REJECTED", memo?: string) =>
    unwrap(api.POST("/api/v1/org-changes/{id}/approval-steps/{stepId}/decision", { params: { path: { id, stepId } }, body: { decision, memo } })),
  settle: (itemId: string, memo?: string) =>
    unwrap(api.POST("/api/v1/org-changes/{id}/settlement-items/{itemId}/complete", { params: { path: { id, itemId } }, body: { memo } })),
});

/**
 * Submits a draft whose check nobody has seen. What the check finds is read on the draft's page first: "unsent" with
 * something that blocks it, "unread" with something to know.
 */
export async function submitUnseen(id: string): Promise<"sent" | "unsent" | "unread"> {
  const { preflight: check } = await changeCommands(id).preflight();
  if (check?.blockers.length) return "unsent";
  if (!check || check.warnings.length) return "unread";
  try {
    await landed(() => changeCommands(id).submit({ receipt: check.receipt ?? "", acknowledged: [] }), () => readChange(id), (d) => d.status === "IN_APPROVAL");
    return "sent";
  } catch (e) {
    const refusal = refusalOf(e);
    if (refusal === "preflight_blocked") return "unsent";
    if (refusal === "unread") return "unread";
    throw e;
  }
}

/** A new draft carrying a rejected change's content (`supersedesId`), with its own date and reason. */
export const redraftChange = (d: Detail, body: { effectiveDate: string; reason: string }, key: string) =>
  unwrap(
    api.POST("/api/v1/org-changes", {
      params: { header: { "Idempotency-Key": key } },
      body: { kind: d.kind, target: d.target, proposal: d.proposal, supersedesId: d.id, ...body },
    }),
  );

/** The unit a change is about: the unit its first unit op names (a create names its parent), else an ORG_UNIT target. */
export function changeUnitId(d: { target: Detail["target"]; proposal?: Op[] }): string | undefined {
  for (const op of d.proposal ?? []) {
    if (op.op === "DISSOLVE_ORG_UNIT" || op.op === "RENAME_ORG_UNIT" || op.op === "MOVE_ORG_UNIT") return op.orgUnitId;
    if (op.op === "REASSIGN_ORG_UNIT") return op.fromOrgUnit;
    if (op.op === "CREATE_ORG_UNIT") return op.parentId ?? undefined;
  }
  return d.target.kind === "ORG_UNIT" && d.target.ref !== NO_REF ? d.target.ref : undefined;
}
/** The ref the server gives a target that does not exist yet (a site or region being created). */
export const NO_REF = "00000000-0000-0000-0000-000000000000";

/** How a refused command reads on the record. Everything else is shown as the server's message. */
export type Refusal = "preflight_blocked" | "unread" | "frozen" | "conflict" | "date" | "denied" | "other";
export function refusalOf(e: unknown): Refusal {
  if (!(e instanceof ApiError)) return "other";
  if (e.status === 403) return "denied";
  if (e.code === "preflight_blocked") return "preflight_blocked";
  if (e.code === "org_change.refuse.check_changed" || e.code === "org_change.refuse.warning_unacknowledged") return "unread";
  if (e.status === 409 && e.code === "effective_date_frozen") return "frozen";
  if (e.status === 409) return "conflict";
  // 422 carries no field pointer; the only date rule today is "today or later (KST)".
  if (e.status === 422 && /effectiveDate|effective_date/.test(e.message)) return "date";
  return "other";
}
/** How many blockers a `preflight_blocked` refusal names (every blocker code is in `reasons`). */
export const blockerCount = (e: unknown) => (e instanceof ApiError ? e.reasons.length : 0);
/** The server's own words for a refusal (shown inside a blocked panel). */
export const refusalMessage = (e: unknown) => (e instanceof ApiError && e.fromServer ? e.message : undefined);

/** Who already did what a command asked, when it was not this viewer: a 409 retry that someone else beat (3.7). */
export type Elsewhere = { name: string | null; at?: string };
/** The status change into one of `to`, when someone other than this viewer made it. */
export function movedElsewhere(d: Detail, to: readonly string[]): Elsewhere | undefined {
  const e = [...d.events].reverse().find((x) => x.toStatus !== undefined && to.includes(x.toStatus));
  return e && e.actor !== me() ? { name: e.actorName, at: e.at } : undefined;
}
/**
 * A command without an Idempotency-Key, probed (lib/react/landed): resolves to undefined when this viewer's
 * command took effect, or to who did it first when the record already showed it done by someone else.
 */
export async function probed(run: () => Promise<unknown>, refetch: () => Promise<{ data?: Detail }>, took: (d: Detail) => boolean, by: (d: Detail) => Elsewhere | undefined) {
  if ((await landed(run, refetch, took)) !== LANDED) return undefined;
  const now = (await refetch()).data;
  return now && by(now);
}

/** The tenant settings in force; the org screens read `approval.policy.org_structure` from it (decisions #26). */
export const orgPolicyQuery = { ...get("/api/v1/settings"), staleTime: 5 * 60_000 };

// --- lane: UX-R2 ORGCHANGE (org-06) ---
/** Live access grants: the dissolve sheet reads the ones scoped to the closing department. */
/**
 * The live grants, held as `{ items }` under the same key the access screens use (features/access `list`), so one cache
 * entry never holds two shapes (the bare array crashed the dissolution sheet once the access screens had read it).
 */
export const grantsQuery = { ...read("/api/v1/access/grants", async () => ({ items: await unwrap(api.GET("/api/v1/access/grants")) })), refetchOnMount: "always" as const };
/**
 * Re-points or ends grants as one batch: the server checks each operation (preview), then the receipt is applied with
 * the actor's passkey. "refused" when the server refused any operation; nothing is written then.
 */
export async function settleGrants(body: S["AccessGrantBatchRequest"]) {
  const p = await unwrap(api.POST("/api/v1/access/grants/preview", { body }));
  if (p.refused) return "refused" as const;
  await unwrap(api.POST("/api/v1/access/grants/apply", { body: { receipt_id: p.receipt_id, step_up: await assertPasskey() } }));
  return "done" as const;
}

// --- lane: CRUD ---
/**
 * Ending a department honestly (CRUD): the server says whether it is deleted (never used: it and its sub-departments
 * leave the record, audited) or dissolution (used: closed, history kept), and the code for the way it does not offer.
 */
export { unitEndQuery } from "../../reference/org/api";

const unitAt = (key: string, id: string) => ({ header: { "Idempotency-Key": key }, path: { orgUnitId: id } });

/** Deletes a never-used department and its sub-departments, pinned to the version read. */
export const eraseUnit = (key: string, id: string, version: number) =>
  unwrap(api.POST("/api/v1/org-structure/units/{orgUnitId}/erase", { params: unitAt(key, id), body: { expected_version: version } }));

/** dissolution of a used department now (setup: undoable; after go-live: applied at once while org changes are not routed). */
export const dissolveUnit = (key: string, id: string, version: number) =>
  unwrap(api.POST("/api/v1/org-structure/units/{orgUnitId}/dissolve", { params: unitAt(key, id), body: { expected_version: version } }));

/** Restores a dissolved department (post-go-live undo), pinned to the version read. */
export const reactivateUnit = (key: string, id: string, version: number) =>
  unwrap(api.POST("/api/v1/org-structure/units/{orgUnitId}/reactivate", { params: unitAt(key, id), body: { expected_version: version } }));

/** A department's head and code, as their full new values (null clears), in either phase. */
const setUnitDetails = (key: string, id: string, body: { expected_version: number; code: string | null; head_employee_id: string | null }) =>
  unwrap(api.PUT("/api/v1/org-structure/units/{orgUnitId}/details", { params: unitAt(key, id), body }));

/** Head appointment uses the existing details command with its version and code. */
export const appointHead = (key: string, unitId: string, employeeId: string | null, details: { expected_version: number; code: string | null }) =>
  setUnitDetails(key, unitId, { ...details, head_employee_id: employeeId });

export type HeadTargetKind = "ORG_UNIT" | "WORKPLACE";
export type HeadRole = "PRIMARY" | "CO_HEAD" | "ACTING";

export type HeadAppointment = S["OrgUnitHeadAppointment"];
export type AppointHeadInput = S["AppointHeadRequest"];
type EndHeadInput = S["EndHeadRequest"];

/** Active and historical head appointments for an org unit. */
export const orgUnitHeadsQuery = (id: string, asOf?: string) => {
  const params = { path: { id }, query: asOf ? { as_of: asOf } : undefined };
  return get("/api/v1/org-units/{id}/heads", { params });
};

/** Active and historical head appointments for a workplace. */
export const workplaceHeadsQuery = (workplaceId: string, asOf?: string) => {
  const params = { path: { workplaceId }, query: asOf ? { as_of: asOf } : undefined };
  return get("/api/v1/workplaces/{workplaceId}/heads", { params });
};

/** Appoint a primary, co-head, or dated acting head for an org unit. */
export const appointOrgUnitHead = (key: string, id: string, body: AppointHeadInput) =>
  unwrap(
    api.POST("/api/v1/org-units/{id}/heads", {
      params: { path: { id }, header: { "Idempotency-Key": key } },
      body,
    }),
  );

/** Appoint a primary, co-head, or dated acting head for a workplace. */
export const appointWorkplaceHead = (key: string, workplaceId: string, body: AppointHeadInput) =>
  unwrap(
    api.POST("/api/v1/workplaces/{workplaceId}/heads", {
      params: { path: { workplaceId }, header: { "Idempotency-Key": key } },
      body,
    }),
  );

/** End an existing org-unit or workplace head appointment on an optional inclusive date. */
export const endOrgHeadAppointment = (key: string, appointmentId: string, body: EndHeadInput = {}) =>
  unwrap(
    api.POST("/api/v1/org-heads/{appointmentId}/end", {
      params: { path: { appointmentId }, header: { "Idempotency-Key": key } },
      body,
    }),
  );


/** Every scheduled action for one unit, read atomically before the timeline is shown. */
export const scheduledUnitChangesQuery = (unitId: string) => {
  const query = { status: ["APPROVED" as const], target_ref: unitId, limit: CHANGES_PAGE };
  return read("/api/v1/org-changes", async ({ signal } = {}) => {
    const items: S["OrgChangeSummary"][] = [];
    let total = 0;
    do {
      const page = await unwrap(api.GET("/api/v1/org-changes", { params: { query: { ...query, offset: items.length } }, signal }));
      items.push(...page.items);
      total = page.total;
      if (!page.items.length && items.length < total) throw new Error("org-change timeline is incomplete");
    } while (items.length < total);
    return items;
  }, { query });
};
