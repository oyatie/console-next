// The words a close plan's refusals are shown in (UX-R2 ENDS). Pure; copy from the catalogs.
import { isMessageId, t } from "@console/i18n";
import type { ClosePlanView } from "./domain/plan";
import { domainText, periodText } from "../periods/present";

/** What stood in the way of a close: a person or a department, or a locked period, which holds for everybody and is told once. */
export type CloseRefusal = { employee_id?: string; org_unit_id?: string; code?: string; domain?: string; lock_id?: string; period_start?: string; period_end?: string };

/** The locked periods a refusal names, each with its lock. */
export const lockedOf = (refusals: readonly CloseRefusal[]) =>
  refusals.filter((r) => r.domain && r.lock_id).map((r) => ({ lock: r.lock_id!, domain: domainText(r.domain!), period: periodText({ periodStart: r.period_start!, periodEnd: r.period_end! }) }));
/** They in one sentence with what to do next; empty when none is locked. */
export function lockedText(refusals: readonly CloseRefusal[]) {
  const locked = lockedOf(refusals);
  return locked.length > 0 ? t("workplace.close.periodLocked", { count: locked.length, periods: locked.map((l) => `${l.domain} ${l.period}`).join(", ") }) : "";
}
export const namedOf = (refusals: readonly CloseRefusal[]) => refusals.filter((r) => r.employee_id || r.org_unit_id);

/** Why a refused or failed line could not apply, in the user's words (the server's code otherwise). */
export function whyText(code: string) {
  const id = `workplace.close.why.${code}`;
  return isMessageId(id) ? t(id) : t("workplace.close.why.other", { code });
}

/** The name a refusal's subject has on this sheet (a person or a department), or its id. */
export const subjectName = (view: ClosePlanView, r: { employee_id?: string | null; org_unit_id?: string | null }) =>
  view.people.find((p) => p.employee_id === r.employee_id)?.name ?? view.units.find((u) => u.org_unit_id === r.org_unit_id)?.name ?? r.employee_id ?? r.org_unit_id ?? "";
