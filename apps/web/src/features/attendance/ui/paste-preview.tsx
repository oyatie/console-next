// SPDX-License-Identifier: LicenseRef-Proprietary
import { t, type MessageId } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { SectionHead } from "../../../ui/card/section-head";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Sheet } from "../../../ui/sheet/sheet";
import { Table, type Column } from "../../../ui/table";
import { SelectField } from "../../../ui/select/select-field";
import { typedHours } from "../domain/buckets";
import type { PasteRefusal, PasteResult, refusedOn } from "../domain/grid";
import type { PasteCheck, PasteLeft } from "../domain/paste-hours";
import type { PasteTitle, TitleReading } from "../domain/paste-titles";
import { refusalText, type heldOn } from "../present";

export type PastePerson = {
  employee_id: string; employee_number: string | null; name: string; own: boolean; closed: boolean;
  /** Whether the person is on the sheet that day; every day when absent. */
  on?: (date: string) => boolean;
  /** What the day holds before the paste. */
  held?: (date: string) => ReturnType<typeof heldOn>;
  /** Why a value cannot be saved on that day. */
  refused?: ReturnType<typeof refusedOn>;
};
type PreviewRow = { key: string; employeeNumber: string | null; name: string; sourceName: string | null; department: string | null; writable: boolean; values: Record<string, string> };

const refusalKey: Record<PasteRefusal, MessageId> = {
  employeeNumberHeader: "attendanceRecords.paste.refusal.employeeNumberHeader",
  employeeNumberRequired: "attendanceRecords.paste.refusal.employeeNumberRequired",
  dayHeaderRequired: "attendanceRecords.paste.refusal.dayHeaderRequired",
  wrongMonth: "attendanceRecords.paste.refusal.wrongMonth",
  dayOutsideMonth: "attendanceRecords.paste.refusal.dayOutsideMonth",
  duplicateDay: "attendanceRecords.paste.refusal.duplicateDay",
  unlabelledMultiRow: "attendanceRecords.paste.refusal.unlabelledMultiRow",
  unsupportedRowType: "attendanceRecords.paste.refusal.unsupportedRowType",
  uncertainDays: "attendanceRecords.paste.refusal.uncertainDays",
  clockOutOnly: "attendanceRecords.paste.refusal.clockOutOnly",
  noCells: "attendanceRecords.paste.refusal.noCells",
};

const whyText = (why: PasteLeft["why"]) => {
  if (why === "rowTitle" || why === "rowsClash" || why === "noBasicHours" || why === "breaksDiffer" || why === "breakWithoutTimes") return t(`attendanceRecords.paste.left.${why}`);
  return why === "clockOutOnly" || why === "employeeNumberRequired" ? t(refusalKey[why]) : refusalText(why);
};

const takes = (person: PastePerson | undefined, date: string) => Boolean(person && !person.own && !person.closed && (person.on?.(date) ?? true));

/** Dates in runs: "09-21–09-30 · 10-05". */
function runsText(dates: readonly string[]): string {
  const runs: string[][] = [];
  for (const date of dates) {
    const run = runs.at(-1);
    if (run && Date.parse(date) - Date.parse(run.at(-1)!) === 86_400_000) run.push(date);
    else runs.push([date]);
  }
  return runs.map((run) => [...new Set([run[0]!, run.at(-1)!])].map((date) => date.slice(5)).join("–")).join(" · ");
}

function readingText(reading: TitleReading, title: PasteTitle): string {
  const [kind, minutes] = reading.split("/") as [Exclude<TitleReading, `${string}/m`>, string | undefined];
  const text = t(`attendanceRecords.paste.title.${kind}`);
  // The unit matters only where plain numbers stand under the title.
  return title.options.some((x) => x === `${kind}/m`) ? `${text} · ${t(minutes ? "attendanceRecords.paste.title.minutes" : "attendanceRecords.paste.title.hours")}` : text;
}

/** One line per person and reason, with every day it holds. */
function lines<T extends { number: string; name: string; why: string }>(items: readonly T[], texts: (x: T) => readonly string[]) {
  const found = new Map<string, { number: string; name: string; why: T["why"]; texts: string[][] }>();
  for (const x of items) {
    const key = `${x.number}|${x.name}|${x.why}`, line = found.get(key) ?? { number: x.number, name: x.name, why: x.why, texts: [] as string[][] };
    line.texts.push([...texts(x)]);
    found.set(key, line);
  }
  return [...found].map(([key, { texts: held, ...line }]) => ({ key, ...line, texts: held[0]!.map((_, i) => held.map((x) => x[i]!).join(" · ")) }));
}
const whose = () => [
  { header: t("attendanceRecords.grid.number"), cell: (x: { number: string }) => x.number || "–", fit: true },
  { header: t("attendanceRecords.grid.name"), cell: (x: { name: string }) => x.name || "–", fit: true },
];

/** Every attendance paste stops here until the user reviews the target people, dates, values, and skipped input. */
export function PastePreviewSheet({ plan, people, month, onAnswer, onClose, onAccept }: { plan: PasteResult; people: readonly PastePerson[]; month: string; onAnswer?: (key: string, reading: TitleReading) => void; onClose: () => void; onAccept: () => void }) {
  const identities = new Map(plan.identities.map((identity) => [identity.r, identity] as const));
  const groups = new Map<string, PreviewRow>();
  for (const cell of plan.cells) {
    const person = people[cell.r];
    if (!person) continue;
    const identity = identities.get(cell.r);
    const row = groups.get(person.employee_id) ?? { key: person.employee_id, employeeNumber: person.employee_number, name: person.name, sourceName: identity?.name || null, department: identity?.department || null, writable: false, values: {} };
    row.writable ||= takes(person, cell.date);
    const held = person.held?.(cell.date);
    row.values[cell.date] = held && !held.same(cell.value) ? t("attendanceRecords.paste.change", { before: held.text, after: cell.value }) : cell.value;
    groups.set(person.employee_id, row);
  }
  const rows = [...groups.values()];
  const titles = plan.titles ?? [], open = titles.some((x) => x.reading === null);
  const taken = plan.cells.filter((cell) => takes(people[cell.r], cell.date));
  // A value that cannot be saved goes in marked, to be put right in its square: it is named here and not counted.
  const refused = taken.flatMap((cell): PasteLeft[] => {
    const person = people[cell.r]!, why = person.refused?.(cell);
    return why ? [{ r: cell.r, number: person.employee_number ?? "", name: person.name, date: cell.date, words: cell.value, why }] : [];
  });
  const named = new Set(plan.left?.map((x) => `${x.r}|${x.date}`));
  const left = lines([...(plan.left ?? []), ...refused.filter((x) => !named.has(`${x.r}|${x.date}`))], (x) => [`${x.date.slice(5)} ${x.words}`]);
  const checks = lines(plan.checks ?? [], ({ at, sheet, read }: PasteCheck) => {
    const place = "date" in at ? at.date.slice(5) : at.title;
    return [`${place} ${sheet}`.trim(), `${place} ${typedHours(read)}`.trim()];
  });
  // What the grid holds on a day the sheet has nothing for stays as it is, so it is named.
  const kept = lines((plan.blank ?? []).flatMap(({ r, date }) => {
    const person = people[r], held = takes(person, date) ? person!.held?.(date) : undefined;
    return held ? [{ number: person!.employee_number ?? "", name: person!.name, why: "", text: `${date.slice(5)} ${held.text}` }] : [];
  }), (x) => [x.text]);
  const dates = [...new Set(plan.cells.map((cell) => cell.date))].sort();
  const cells = plan.cells.length;
  const writable = taken.length - refused.length;
  const accept = !plan.refusal && !open && writable > 0;
  const columns: Column<PreviewRow>[] = [
    { header: t("attendanceRecords.grid.number"), cell: (row) => row.employeeNumber ?? "–", fit: true },
    { header: t("attendanceRecords.paste.preview.name"), cell: (row) => row.sourceName && row.sourceName !== row.name ? `${row.sourceName} → ${row.name}` : row.name },
    { header: t("attendanceRecords.paste.preview.department"), cell: (row) => row.department ?? "–" },
    { header: t("attendanceRecords.paste.preview.status"), cell: (row) => t(row.writable ? "attendanceRecords.paste.preview.writable" : "attendanceRecords.paste.preview.locked"), fit: true },
    ...dates.map((date) => ({ header: date.slice(5), cell: (row: PreviewRow) => row.values[date] ?? "–", fit: true })),
  ];
  return (
    <Sheet
      open
      title={t("attendanceRecords.paste.preview.title")}
      onClose={onClose}
      consequence={open ? t("attendanceRecords.paste.title.first") : t("attendanceRecords.paste.preview.summary", { month, people: rows.length, cells, writable, locked: cells - taken.length })}
      notice={plan.refusal && <p role="alert">{[t(refusalKey[plan.refusal]), plan.refusedDays].filter(Boolean).join(" · ")}</p>}
      actions={
        <>
          <Button onClick={onClose}>{t("attendance.close")}</Button>
          {accept && <Button variant="primary" onClick={onAccept}>{t("attendanceRecords.paste.preview.accept", { cells: writable })}</Button>}
        </>
      }
    >
      {titles.length > 0 && <>
        <SectionHead id="att-paste-titles" level={3}>{t("attendanceRecords.paste.title.head")}</SectionHead>
        {titles.map((x) => (
          <SelectField
            key={x.key}
            label={[x.title, x.samples.join(", ")].filter(Boolean).join(" · ")}
            options={x.options.map((id) => ({ id, label: readingText(id, x) }))}
            value={x.reading}
            onChange={(id) => onAnswer?.(x.key, id as TitleReading)}
            placeholder={t("attendanceRecords.paste.title.choose")}
          />
        ))}
      </>}
      <KeyValue items={[
        ...(plan.missing.length ? [{ key: "missing", label: t("attendanceRecords.paste.preview.missing"), value: plan.missing.join(" · ") }] : []),
        ...(plan.ignoredColumns.length ? [{ key: "ignored", label: t("attendanceRecords.paste.preview.ignored"), value: plan.ignoredColumns.join(" · ") }] : []),
        ...(plan.ignoredRows?.length ? [{ key: "ignoredRows", label: t("attendanceRecords.paste.preview.ignoredRows"), value: plan.ignoredRows.join(" · ") }] : []),
        ...(plan.outside?.length ? [{ key: "outside", label: t("attendanceRecords.paste.outside"), value: runsText(plan.outside) }] : []),
      ]} />
      {left.length > 0 && <>
        <SectionHead id="att-paste-left" level={3}>{t("attendanceRecords.paste.preview.left")}</SectionHead>
        <Table
          label={t("attendanceRecords.paste.preview.left")}
          rows={left}
          rowId={(x) => x.key}
          columns={[
            ...whose(),
            { header: t("attendanceRecords.paste.preview.values"), cell: (x) => x.texts[0]! },
            { header: t("attendanceRecords.paste.preview.why"), cell: (x) => whyText(x.why) },
          ]}
        />
      </>}
      {checks.length > 0 && <>
        <SectionHead id="att-paste-checks" level={3}>{t("attendanceRecords.paste.checks")}</SectionHead>
        <Table
          label={t("attendanceRecords.paste.checks")}
          rows={checks}
          rowId={(x) => x.key}
          columns={[
            ...whose(),
            { header: t("attendanceRecords.paste.sheet"), cell: (x) => x.texts[0]! },
            { header: t("attendanceRecords.paste.read"), cell: (x) => x.texts[1]! },
            { header: t("attendanceRecords.paste.preview.why"), cell: (x) => t(`attendanceRecords.paste.check.${x.why}`) },
          ]}
        />
      </>}
      {kept.length > 0 && <>
        <SectionHead id="att-paste-kept" level={3}>{t("attendanceRecords.paste.kept")}</SectionHead>
        <Table
          label={t("attendanceRecords.paste.kept")}
          rows={kept}
          rowId={(x) => x.key}
          columns={[...whose(), { header: t("attendanceRecords.paste.keptValues"), cell: (x) => x.texts[0]! }]}
        />
      </>}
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
