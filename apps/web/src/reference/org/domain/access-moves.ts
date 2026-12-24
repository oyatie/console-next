// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t } from "@console/i18n";

type Row = { state: string };
type Shown = Row & { code?: string; to?: string | null };

const KIND: Record<string, "move" | "end"> = { MOVES: "move", MOVED: "move", ENDS: "end", ENDED: "end" };

/** What happens to the access on the closing departments, in one line. */
export const accessSummary = (rows: readonly Row[]) =>
  (["move", "end", "open"] as const)
    .map((kind) => ({ kind, count: rows.filter((r) => (KIND[r.state] ?? "open") === kind).length }))
    .filter((x) => x.count > 0)
    .map((x) => t(`orgChange.access.${x.kind}`, { count: x.count }))
    .join(" · ");

/** What happens to one person's access, or why it did not. */
export function accessStateText({ state, code, to }: Shown) {
  const why = [`orgChange.access.code.${code}`, "orgChange.access.code.other"].find(isMessageId)!;
  const id = `orgChange.access.state.${state}`;
  return isMessageId(id) ? t(id, { to: to ?? "", why: t(why) }) : t("orgChange.access.state.UNDECIDED");
}
