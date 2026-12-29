// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";

type Report = components["schemas"]["OrgChangePreflightReport"];

/** What a change's check informs of. */
export type Found = components["schemas"]["OrgChangePreflightWarning"][];

/** A receipt in two lines: what was done, then what stands in its way. */
const twoLines = (done: string, found: string[]) => [done, found.join(" · ")].filter(Boolean).join("\n");

/** A receipt: what was done, then what the check informs of. */
export const foundText = (message: string, found: Found = []) =>
  twoLines(message, found.flatMap((x) => [`orgChange.preflight.code.${x.code}`].filter(isMessageId).map((id) => t(id, { count: x.count ?? 0 }))));

/** The catalog's words for a code; a recorded refusal keeps it in capitals. */
export function changeCodeText(code = "", count = 0) {
  const own = [code, code.toLowerCase()].flatMap((c) => [`orgChange.preflight.code.${c}`, `orgChange.refused.code.${c}`, `common.failed.code.${c}`]).find(isMessageId);
  return own && t(own, { count });
}

type Refusal = { reasonCode?: string; reason?: string };

/** Whether only the day stood in the way of a change: whoever moves must not have started somewhere on that same day. */
export const dayOnly = (e: Refusal) => e.reasonCode === "ASSIGNMENT_STARTS_ON_MOVE_DATE";

/** Why a due change could not apply. */
export const refusedText = (e: Refusal) =>
  dayOnly(e) ? t("orgChange.scheduled.refused.assignment") : changeCodeText(e.reasonCode) ?? e.reason ?? "";

/** A check's finding: the catalog's words for its code, else the server's. */
export const findingText = (x: { code: string; label: string; count?: number }) =>
  changeCodeText(x.code, x.count) ?? (x.count ? t("orgChange.preflight.item", { label: x.label, count: x.count }) : x.label);

/** A receipt with what a new check found that the change did not show yet. A check cut short is said each time: it is another check. */
export function checkedNote(d: { preflight?: Report | null }, done: string, report?: Report | null) {
  const known = d.preflight?.warnings.map((x) => x.code) ?? [];
  const found = report?.warnings.filter((x) => x.code === "CHECKED_IN_PART" || !known.includes(x.code)) ?? [];
  return { message: twoLines(done, [...(report?.blockers.map(findingText) ?? []), ...found.map(findingText)]), tone: report?.blockers.length ? ("warn" as const) : undefined };
}

/** The receipt of an approval. The last one says which day now applies and what keeps the change from it. */
export const approvedNote = (d: { preflight?: Report | null }, done: string, now?: { status: string; effectiveDate?: string; preflight?: Report | null }): { message: string; tone?: "warn" } =>
  now?.status === "APPROVED" && now.effectiveDate
    ? checkedNote(d, [done, t("orgChange.decided.applies", { date: fmtDate(now.effectiveDate) })].filter(Boolean).join(" · "), now.preflight)
    : { message: done };
