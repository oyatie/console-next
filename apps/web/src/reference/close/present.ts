// The words a close plan's refusals are shown in (UX-R2 ENDS). Pure; copy from the catalogs.
import { isMessageId, t } from "@console/i18n";
import type { ClosePlanView } from "./domain/plan";
import { domainText, periodText } from "../periods/present";

/** What stood in the way of a close: a person or a department, or a locked period, which holds for everybody and is told once. */
export type CloseRefusal = { employee_id?: string; org_unit_id?: string; code?: string; domain?: string; lock_id?: string; period_start?: string; period_end?: string };
type RefusedLine = { employee_id?: string; org_unit_id?: string; subject?: string; code: string };

/** The locked periods a refusal names, each with its lock. */
export const lockedOf = (refusals: readonly CloseRefusal[]) =>
  refusals.filter((r) => r.domain && r.lock_id).map((r) => ({ lock: r.lock_id!, domain: domainText(r.domain!), period: periodText({ periodStart: r.period_start!, periodEnd: r.period_end! }) }));
/** A list's lines: the locked periods as one, then each person or department. After the closing day (`past`) unlocking no longer helps. */
export function refusedLines(refusals: readonly CloseRefusal[], unlocks: boolean, past = false): RefusedLine[] {
  const locked = lockedOf(refusals).map((l) => `${l.domain} ${l.period}`).join(", ");
  return [
    ...(locked ? [{ subject: locked, code: past ? "period_was_locked" : unlocks ? "period_locked" : "period_locked_for_others" }] : []),
    ...refusals.filter((r) => r.employee_id || r.org_unit_id).map((r) => ({ employee_id: r.employee_id, org_unit_id: r.org_unit_id, code: r.code ?? "" })),
  ];
}

/** Why a refused or failed line could not apply, in the user's words (the server's code otherwise). */
export function whyText(code: string) {
  const id = `workplace.close.why.${code}`;
  return isMessageId(id) ? t(id) : t("workplace.close.why.other", { code });
}

/** The name a refusal's subject has on this sheet (a period, a person or a department), or its id. */
export const subjectName = (view: ClosePlanView, r: { subject?: string; employee_id?: string | null; org_unit_id?: string | null }) =>
  r.subject ?? view.people.find((p) => p.employee_id === r.employee_id)?.name ?? view.units.find((u) => u.org_unit_id === r.org_unit_id)?.name ?? r.employee_id ?? r.org_unit_id ?? "";
