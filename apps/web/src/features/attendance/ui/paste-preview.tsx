// SPDX-License-Identifier: LicenseRef-Proprietary
import { t, type MessageId } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Sheet } from "../../../ui/sheet/sheet";
import { Table, type Column } from "../../../ui/table";
import { tally, type PasteRefusal, type PasteResult, type Skip, type Skipped } from "../domain/grid";
import { leftText, withLeft } from "../present";

export type PastePerson = { employee_id: string; employee_number: string | null; name: string; own: boolean; closed: boolean; /** Whether the person is on the sheet that day; every day when absent. */ on?: (date: string) => boolean; /** Why the day is left when this value comes with others. */ left?: (date: string, value: string) => Skip | undefined };
type PreviewRow = { key: string; employeeNumber: string | null; name: string; sourceName: string | null; department: string | null; writable: boolean; skipped: Skipped; values: Record<string, string> };

const refusalKey: Record<PasteRefusal, MessageId> = {
  employeeNumberHeader: "attendanceRecords.paste.refusal.employeeNumberHeader",
  employeeNumberRequired: "attendanceRecords.paste.refusal.employeeNumberRequired",
  dayHeaderRequired: "attendanceRecords.paste.refusal.dayHeaderRequired",
  wrongMonth: "attendanceRecords.paste.refusal.wrongMonth",
  dayOutsideMonth: "attendanceRecords.paste.refusal.dayOutsideMonth",
  duplicateDay: "attendanceRecords.paste.refusal.duplicateDay",
  unlabelledMultiRow: "attendanceRecords.paste.refusal.unlabelledMultiRow",
  unsupportedRowType: "attendanceRecords.paste.refusal.unsupportedRowType",
  clockOutOnly: "attendanceRecords.paste.refusal.clockOutOnly",
  noCells: "attendanceRecords.paste.refusal.noCells",
};

/** Whether a person's days are taken, and how many of them are left out and why. */
const statusText = ({ writable, skipped }: PreviewRow) => {
  if (writable) return withLeft(t("attendanceRecords.paste.preview.writable"), skipped);
  return Object.keys(skipped).some((why) => why !== "locked") ? leftText(skipped) : t("attendanceRecords.paste.preview.locked");
};

const takes = (person: PastePerson | undefined, date: string) => Boolean(person && !person.own && !person.closed && (person.on?.(date) ?? true));

/** Every attendance paste stops here until the user reviews the target people, dates, values, and skipped input. */
export function PastePreviewSheet({ plan, people, month, onClose, onAccept }: { plan: PasteResult; people: readonly PastePerson[]; month: string; onClose: () => void; onAccept: () => void }) {
  const identities = new Map(plan.identities.map((identity) => [identity.r, identity] as const));
  const groups = new Map<string, PreviewRow>();
  const skipped: Skipped = {};
  let writable = 0, locked = 0;
  for (const cell of plan.cells) {
    const person = people[cell.r];
    const why = takes(person, cell.date) ? person?.left?.(cell.date, cell.value) : "locked";
    if (!why) writable += 1;
    else if (why === "locked") locked += 1;
    else tally(skipped, why);
    if (!person) continue;
    const identity = identities.get(cell.r);
    const row = groups.get(person.employee_id) ?? { key: person.employee_id, employeeNumber: person.employee_number, name: person.name, sourceName: identity?.name || null, department: identity?.department || null, writable: false, skipped: {}, values: {} };
    row.writable ||= !why;
    if (why) tally(row.skipped, why);
    row.values[cell.date] = cell.value;
    groups.set(person.employee_id, row);
  }
  const rows = [...groups.values()];
  const dates = [...new Set(plan.cells.map((cell) => cell.date))].sort();
  const cells = plan.cells.length;
  const accept = !plan.refusal && writable > 0;
  const columns: Column<PreviewRow>[] = [
    { header: t("attendanceRecords.grid.number"), cell: (row) => row.employeeNumber ?? "–", fit: true },
    { header: t("attendanceRecords.paste.preview.name"), cell: (row) => row.sourceName && row.sourceName !== row.name ? `${row.sourceName} → ${row.name}` : row.name },
    { header: t("attendanceRecords.paste.preview.department"), cell: (row) => row.department ?? "–" },
    { header: t("attendanceRecords.paste.preview.status"), cell: statusText, fit: true },
    ...dates.map((date) => ({ header: date.slice(5), cell: (row: PreviewRow) => row.values[date] ?? "–", fit: true })),
  ];
  return (
    <Sheet
      open
      title={t("attendanceRecords.paste.preview.title")}
      onClose={onClose}
      consequence={withLeft(t("attendanceRecords.paste.preview.summary", { month, people: rows.length, cells, writable, locked }), skipped)}
      notice={plan.refusal && <p role="alert">{t(refusalKey[plan.refusal])}</p>}
      actions={
        <>
          <Button onClick={onClose}>{t("attendance.close")}</Button>
          {accept && <Button variant="primary" onClick={onAccept}>{t("attendanceRecords.paste.preview.accept", { cells: writable })}</Button>}
        </>
      }
    >
      <KeyValue items={[
        ...(plan.missing.length ? [{ key: "missing", label: t("attendanceRecords.paste.preview.missing"), value: plan.missing.join(" · ") }] : []),
        ...(plan.ignoredColumns.length ? [{ key: "ignored", label: t("attendanceRecords.paste.preview.ignored"), value: plan.ignoredColumns.join(" · ") }] : []),
      ]} />
      {rows.length > 0 && (
        <Table
          label={t("attendanceRecords.paste.preview.table")}
          rows={rows}
          rowId={(row) => row.key}
          columns={columns}
        />
      )}
    </Sheet>
  );
}
