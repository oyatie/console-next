// The words a close plan's refusals are shown in (UX-R2 ENDS). Pure; copy from the catalogs.
import { isMessageId, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { ClosePlanView } from "./domain/plan";
import { domainText, periodText } from "../periods/present";

/**
 * What stood in the way of a close: a person or a department; a locked period, which holds for everybody and is told
 * once; or a person's exit from before the plan (`exit_case_id`) whose own day a locked period holds.
 */
export type CloseRefusal = { employee_id?: string; org_unit_id?: string; exit_case_id?: string; code?: string; day?: string; domain?: string; lock_id?: string; period_start?: string; period_end?: string };
type Period = { lock: string; domain: string; period: string };
/** One line of what was refused: who or which period, why, and the locks and the exit that stand in its way. */
export type RefusedLine = { employee_id?: string; org_unit_id?: string; subject?: string; why: string; locks: Period[]; exit?: string };

const periodOf = (r: CloseRefusal): Period => ({ lock: r.lock_id!, domain: domainText(r.domain!), period: periodText({ periodStart: r.period_start!, periodEnd: r.period_end! }) });
/** A list's lines: the locked periods as one, then each person with an earlier exit, then every other person or department. After the closing day (`past`) unlocking no longer helps. */
export function refusedLines(refusals: readonly CloseRefusal[], unlocks: boolean, past = false): RefusedLine[] {
  const locked = refusals.filter((r) => r.lock_id && !r.employee_id);
  const locks = locked.map(periodOf);
  const exits = new Map<string, CloseRefusal[]>();
  for (const r of refusals) if (r.lock_id && r.employee_id) exits.set(r.employee_id, [...(exits.get(r.employee_id) ?? []), r]);
  return [
    ...(locks.length ? [{
      subject: locks.map((l, i) => t("workplace.close.lockedPeriod", { ...l, day: fmtDate(locked[i]!.day!) })).join(", "),
      why: whyText(past ? "period_was_locked" : unlocks ? "period_locked" : "period_locked_for_others"), locks,
    }] : []),
    ...[...exits].map(([employee_id, held]) => {
      const periods = held.map(periodOf);
      const why = t(`workplace.close.why.exit_day_locked${unlocks ? "" : "_for_others"}`, { day: fmtDate(held[0]!.day!), periods: periods.map((p) => `${p.domain} ${p.period}`).join(", ") });
      return { employee_id, why, locks: periods, exit: held[0]!.exit_case_id };
    }),
    ...refusals.filter((r) => !r.lock_id && (r.employee_id || r.org_unit_id)).map((r) => ({ employee_id: r.employee_id, org_unit_id: r.org_unit_id, why: whyText(r.code ?? ""), locks: [] })),
  ];
}

/** Why a refused or failed line could not apply, in the user's words (the server's code otherwise). */
export function whyText(code: string) {
  const id = [`workplace.close.why.${code}`, `unplaced.why.${code}`, `bulk.refusal.${code}`, `common.failed.code.${code}`].find(isMessageId);
  return id ? t(id) : t("workplace.close.why.other", { code });
}

/** The name a refusal's subject has on this sheet (a period, a person or a department), or its id. */
export const subjectName = (view: ClosePlanView, r: { subject?: string; employee_id?: string | null; org_unit_id?: string | null }) =>
  r.subject ?? view.people.find((p) => p.employee_id === r.employee_id)?.name ?? view.units.find((u) => u.org_unit_id === r.org_unit_id)?.name ?? r.employee_id ?? r.org_unit_id ?? "";
