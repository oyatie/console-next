// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { CHANGE_MODE, ORG_CHANGE_KIND, ORG_HISTORY_ACTION, labeled } from "../../lib/labels";
import type { FeedRow } from "./domain/feed";

export const NAMED = 3;
/** The first names of a list, and how many more there are. */
export const someNames = (names: readonly string[], count = names.length) =>
  t("orgHistory.target.units", { names: names.slice(0, NAMED).join(", "), more: count - Math.min(NAMED, names.length) });

const counted = (row: FeedRow) => t(row.source === "org" ? "orgHistory.target.departments" : "orgHistory.target.records", { count: row.count });
const actions = (row: FeedRow) => (row.actions?.length ? row.actions.map(a => labeled(ORG_HISTORY_ACTION, a).label).join(" · ") : t("orgHistory.action.changed"));

/** An org change by what it does to what: "Assembly team 3 · New". */
export const changeName = (c: { target: { label: string }; kind: string }) => t("orgHistory.batch.change", { label: c.target.label, action: labeled(ORG_CHANGE_KIND, c.kind).label });

/** What a row did, in one line. An undo names the batch it undid, when that batch is among `rows`. */
export function headline(row: FeedRow, rows: readonly FeedRow[]): string {
  if (row.change) return changeName(row.change);
  if (row.registration) return t(row.registration === "legal_entity.create" ? "orgHistory.batch.entityRegistration" : "orgHistory.batch.workplaceRegistration");
  if (row.kind === "UNDO") {
    const undone = rows.find(r => r.id === row.undoes);
    return t("orgHistory.batch.undo", { what: undone ? headline(undone, rows) : counted(row) });
  }
  return t(row.source === "org" ? "orgHistory.batch.org" : "orgHistory.batch.entity", { count: row.count, actions: actions(row) });
}

/** The second line: whom or what it touched, and for an undo when the batch it undid was recorded. */
export function detail(row: FeedRow, rows: readonly FeedRow[]): string | undefined {
  if (row.change) return t("orgHistory.batch.effective", { change: changeName(row.change), date: fmtDate(row.change.effectiveDate) });
  const undone = row.undoes && rows.find(r => r.id === row.undoes);
  if (undone) return t("orgHistory.batch.undoneAt", { at: fmtDateTime(undone.at) });
  return row.units.length ? someNames(row.units, row.count) : undefined;
}

/** What undoing a batch does: what it created is deleted, anything else goes back to what it was. */
export const undoEffect = (row: FeedRow) => t(
  row.actions?.length && row.actions.every(a => a === "org_unit.setup_create" || a.startsWith("CREATE_")) ? "orgHistory.pane.effect.created" : "orgHistory.pane.effect.changed",
  { what: counted(row) },
);

export const historyMode = (row: FeedRow) => (row.mode ? labeled(CHANGE_MODE, row.mode).label : "—");
