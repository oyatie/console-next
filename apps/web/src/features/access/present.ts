// Labels for the access screens: domains, levels, reasons and states by catalog id (never the server key), one-line role
// summaries, and the scope as every consequence names it.
import { isMessageId, t, type MessageId } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { codeText } from "../../lib/labels";
import { personLabel, type PersonIdentity } from "../../reference/person/present";
import { domainText, levelText } from "../../reference/authz/present";
export { domainText, levelText };
import { lastDay } from "./domain/grants";
import { namesPeople } from "./domain/grid";
import type { DraftLifecycleStep } from "./domain/policy-lifecycle";
import { find, reach, type OrgNode, type Scope } from "./domain/scope";
import type { AccessGrant, AccessRoleLine, AccessScope, Account, PreviewItem } from "./api";
import type { AccessReviewItem } from "./api/policy";

export const domainHelp = (key: string) => codeText(`accessCodes.domain.${key}.help`, "");
export const enforcementText = (e: string) => codeText(`accessCodes.enforcement.${e}`, e);
/** Only a server-scheduled preview carries an activation time. */
export const scheduledText = (item: Pick<PreviewItem, "enforcement_after" | "activates_at">) =>
  item.enforcement_after === "SCHEDULED" && item.activates_at
    ? t("access.grant.scheduled", { at: fmtDateTime(item.activates_at) }) : null;
/** A saved scheduled grant keeps its server deadline visible in the receipt. */
export const grantDoneText = (name: string, grants: readonly AccessGrant[]) => {
  const at = grants.find((g) => g.enforcement === "SCHEDULED" && g.activates_at)?.activates_at;
  return t(at ? "access.grant.done.scheduled" : "access.grant.done", { name, count: grants.length, at: at ? fmtDateTime(at) : "" });
};
/** Why the server refused one operation of a batch, by its code; an unknown code falls back to the server's own words. */
export const refusalText = (r: { code: string; message: string } | null | undefined) => (r ? codeText(`accessCodes.refusal.${r.code}`, r.message) : t("access.refused"));
/** Screen refusal lookup for role delete / access request commands (`CommandError` / `failureText` `own`). */
export const accessRefusal = (code: string) => {
  const key = `accessCodes.refusal.${code}`;
  return isMessageId(key) ? t(key) : undefined;
};

/** "HR records create & edit, org view": each line by the levels beyond view (view alone when it is the only one). */
export const linesText = (lines: readonly AccessRoleLine[]) =>
  lines.map((l) => `${domainText(l.domain)} ${l.levels.filter((v) => v !== "view" || l.levels.length === 1).map(levelText).join("·")}`).join(" · ");

/** The lines of a role, and that they name people where the role does not read them anyway. */
export const roleText = (lines: readonly AccessRoleLine[]) =>
  namesPeople(lines) ? t("accessGrants.names", { role: linesText(lines) }) : linesText(lines);

/**
 * What an exit line shows beside the person, for these levels at this kind of place. A role is made before its places
 * are known, so the amounts name theirs.
 */
export const exitOpens = (levels: readonly string[], kind?: Scope["kind"]) => {
  const edits = levels.includes("edit");
  return [
    t("accessGrants.exit.view"),
    ...(edits || levels.includes("approve") ? [t("accessGrants.exit.reason")] : []),
    ...(edits ? [t("accessGrants.exit.notice")] : []),
    ...(edits && kind !== "DEPARTMENT" ? [t(kind ? "accessGrants.exit.amounts" : "accessGrants.exit.amounts.above")] : []),
  ].join(" · ");
};

/** What managing access opens at this kind of place, and what stays with a wider one. */
export const managingOpens = (kind: Scope["kind"]) =>
  [
    t("accessGrants.manage.grants"),
    ...(kind === "DEPARTMENT" ? [t("accessCodes.caveat.accounts_from_workplace")] : [t("accessGrants.manage.logins")]),
    t(kind === "TENANT" ? "accessGrants.manage.roles" : "accessCodes.caveat.tenant_wide_roles"),
  ].join(" · ");

/** What editing the HR record also shows of an exit: the statutory register states the reason. */
export const recordsOpen = () => [t("accessGrants.records.reason"), t("accessGrants.exit.notice")].join(" · ");

/** An appointment is recorded on the person's card and a login is managed on the accounts page; both open with the HR record alone. */
export const withoutRecords = (domain: "appointment" | "access", lines: readonly { domain: string; levels: readonly string[] }[]) =>
  lines.some((l) => l.domain === domain && l.levels.includes("edit")) && !lines.some((l) => l.domain === "hr_basic" && l.levels.length);

/** "<entity> and below, n people" or "whole company, n people" for a scope being chosen (the count is today's headcount). */
export function scopeLabel(roots: readonly OrgNode[], v: Scope) {
  const n = reach(roots, v) ?? 0;
  if (v.kind === "TENANT") return t("access.scope.tenant.label", { count: n });
  const name = (v.node_id && find(roots, v.node_id)?.node.name) || "";
  return t(v.include_descendants ? "access.scope.below.label" : "access.scope.only.label", { name, count: n });
}

/** A stored scope by its name: the one the server sends with it, else the tree's (a list read may omit it). */
export const storedScope = (s: AccessScope, roots: readonly OrgNode[] = []) =>
  s.kind === "TENANT"
    ? t("access.scope.tenant")
    : t(s.include_descendants ? "access.scope.below.short" : "access.scope.only.short", { name: s.node_name || (s.node_id && find(roots, s.node_id)?.node.name) || "" });

export function reviewScopeText(item: Pick<AccessReviewItem, "scope_kind" | "scope_label" | "scope_node_id" | "scope_include_descendants">) {
  if (item.scope_kind === "TENANT") return t("access.scope.tenant");
  const id = item.scope_node_id;
  const name = id && item.scope_label !== item.scope_kind ? `${item.scope_label} (${id})` : id || item.scope_label;
  return item.scope_include_descendants == null ? name : t(item.scope_include_descendants ? "access.scope.below.short" : "access.scope.only.short", { name });
}

/** A stored scope with today's headcount when the tree still holds its node (name, "and below", today's count). */
export const scopeText = (roots: readonly OrgNode[], s: AccessScope) => (reach(roots, s) == null ? storedScope(s, roots) : scopeLabel(roots, s));

const ISO_DAY = new Intl.DateTimeFormat("en-CA", { timeZone: "Asia/Seoul", year: "numeric", month: "2-digit", day: "2-digit" });
const fmtIsoDay = (v: string) => {
  if (/^\d{4}-\d{2}-\d{2}$/.test(v)) return v;
  const d = new Date(v);
  return Number.isNaN(d.getTime()) ? v : ISO_DAY.format(d);
};

/** "go-live ~ last day" for a grant waiting for go-live, else its first day; an open end reads "from ...". */
export function periodText(g: { valid_from: string; valid_to?: string | null; activates_at?: string | null; enforcement: string }) {
  const from = g.enforcement === "PREPARED" ? t("access.period.golive") : g.enforcement === "SCHEDULED" && g.activates_at ? fmtDateTime(g.activates_at) : fmtIsoDay(g.valid_from);
  const to = lastDay(g.valid_to);
  return to ? t("access.period", { from, to: fmtIsoDay(to) }) : t("access.period.open", { from });
}

/** "until <date>" or "no end date" from an exclusive wire end. */
export const untilText = (validTo: string | null | undefined) => {
  const d = lastDay(validTo);
  return d ? t("access.until", { date: fmtIsoDay(d) }) : t("access.until.none");
};

export const accountLabel = (a: PersonIdentity | undefined, fallback: string, peers: readonly PersonIdentity[] = []) =>
  personLabel(a ?? { id: fallback }, peers).text;

/** Join current account facts onto a grant; retain its snapshot when the account is unavailable. */
export const grantPerson = (g: AccessGrant, accounts: readonly Account[]): PersonIdentity =>
  accounts.find((a) => a.id === g.account_id) ?? { id: g.account_id, display_name: g.account_display_name, employee_number: g.account_employee_number, org_unit: g.account_unit };

const POLICY_STATUS_KEYS: Readonly<Record<string, MessageId>> = {
  draft: "accessPolicies.status.draft",
  review_pending: "accessPolicies.status.review_pending",
  approved_for_promotion: "accessPolicies.status.approved_for_promotion",
  rejected: "accessPolicies.status.rejected",
  enforced: "accessPolicies.status.enforced",
  shadow: "accessPolicies.status.shadow",
  retired: "accessPolicies.status.retired",
  valid: "accessPolicies.status.valid",
  invalid: "accessPolicies.status.invalid",
};

const POLICY_STEP_KEYS: Readonly<Record<DraftLifecycleStep, MessageId>> = {
  draft: "accessPolicies.lifecycle.draft",
  validated: "accessPolicies.lifecycle.validated",
  review: "accessPolicies.lifecycle.review",
  approved: "accessPolicies.lifecycle.approved",
};

export function policyStatusLabel(status: string): string {
  const key = POLICY_STATUS_KEYS[status];
  return key ? t(key) : status || "—";
}

/** A rule permits or forbids, a decision allows or denies: one pair of words for both. */
export function policyEffectLabel(effect: string | undefined): string {
  if (effect === "permit" || effect === "allow") return t("accessCheck.effect.allow");
  return effect === "forbid" || effect === "deny" ? t("accessCheck.effect.deny") : effect || "—";
}

export function policyLifecycleStepLabel(step: DraftLifecycleStep): string {
  return t(POLICY_STEP_KEYS[step]);
}
