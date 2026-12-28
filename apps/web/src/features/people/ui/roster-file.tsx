// SPDX-License-Identifier: LicenseRef-Proprietary
// The staff list as a sheet: which columns the screen's are, their headings, and the server's codes in words.
import { t } from "@console/i18n";
import { EMPLOYEE_STATUS, EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { readDelimited } from "../../../lib/pure/sheet-text";
import type { SheetCell } from "../../../lib/sheet-write";
import type { Selection } from "../../../ui/long-table/selection";
import { OPTIONAL_COLUMNS, type ColumnId } from "../domain/columns";
import { retentionEnd } from "../domain/roster";

/** The columns a file may have, in its order. The name and the number always lead it, as on screen. */
export const FILE_COLUMNS = [
  "company", "workplace", "org_unit", "position", "position_kind", "grade", "employment_type", "hire_date", "employment_status",
  "exit_date", "keep_until", "job", "contract_end_date", "leave_remaining", "birth_date", "sex", "phone", "address",
] as const;
export type FileColumn = (typeof FILE_COLUMNS)[number];
/** Shown to those who edit people. */
const PERSONAL: readonly FileColumn[] = ["birth_date", "sex", "phone", "address"];
const DAYS: readonly string[] = ["hire_date", "exit_date", "contract_end_date", "birth_date"];

const ON_SCREEN: Record<ColumnId, readonly FileColumn[]> = {
  entity: ["company"],
  unit: ["workplace", "org_unit"],
  position: ["position", "position_kind", "grade"],
  type: ["employment_type"],
  hired: ["hire_date"],
  status: ["employment_status"],
  next: [],
};
export const screenColumns = (shown: readonly ColumnId[], exited: boolean): FileColumn[] =>
  exited ? ["company", "exit_date", "keep_until"] : OPTIONAL_COLUMNS.filter((id) => shown.includes(id)).flatMap((id) => ON_SCREEN[id]);
/** `exited`: only those who left have a day until which their record is kept. */
export const offeredColumns = (editor: boolean, exited: boolean) =>
  FILE_COLUMNS.filter((c) => (editor || !PERSONAL.includes(c)) && (exited || c !== "keep_until"));

/** The screen's word; the file is read by the import again, so every heading is one it knows. */
export const columnHeading = (key: FileColumn | "name" | "employee_number") =>
  key === "name" ? t("people.col.name")
    : key === "position_kind" ? t("enum.jobTitleKind.POSITION")
      : key === "grade" ? t("enum.jobTitleKind.GRADE")
        : key === "keep_until" ? t("roster.col.keepUntil")
          : t(`import.target.${key}`);

/** As many people as one download names: their ids travel in the address, and the proxy takes 15 KB of address and headers together. */
export const MOST_NAMED = 200;
/** Whose rows the file holds: the ticked people wherever the list stands now, or everybody it matches but those ticked off. */
export const takenQuery = (query: { sort?: string; as_of?: string }, sel: Selection) =>
  sel.kind === "ids" ? { sort: query.sort, as_of: query.as_of, ids: [...sel.ids].join(",") } : { ...query, exclude_ids: [...sel.excluded].join(",") || undefined };

/** A field the company added itself. */
export type OwnColumn = { id: string; label: string; value_type: string };

const day = (value: string): SheetCell => (/^\d{4}-\d\d-\d\d$/.test(value) ? { day: value } : value);
const cell = (key: string, value: string): SheetCell => {
  if (value === "") return "";
  if (DAYS.includes(key) || key === "DATE") return day(value);
  if (key === "leave_remaining" || key === "INTEGER" || key === "DECIMAL") return Number.isFinite(Number(value)) ? Number(value) : value;
  if (key === "employment_type") return label(EMPLOYMENT_TYPE, value);
  // A status nobody has settled is no word the import reads.
  if (key === "employment_status") return value === "UNKNOWN" ? "" : label(EMPLOYEE_STATUS, value);
  if (key === "sex") return value === "MALE" ? t("import.sex.MALE") : value === "FEMALE" ? t("import.sex.FEMALE") : value;
  return value;
};

/** The columns to ask the server for, and its answer as the rows of the sheet. */
export function rosterFile(picked: readonly FileColumn[], own: readonly OwnColumn[]) {
  const columns = ["name", "employee_number", ...FILE_COLUMNS.filter((c) => picked.includes(c))] as const;
  const asked = [...new Set([...columns.map((c) => (c === "keep_until" ? "exit_date" : c)), ...own.map((f) => `rf:${f.id}`)])];
  return {
    asked: asked.join(","),
    /** Such a file takes a passkey. */
    personal: columns.some((c) => (PERSONAL as readonly string[]).includes(c)),
    rows(csv: string): SheetCell[][] {
      const [header = [], ...people] = readDelimited(csv, { delimiter: "," });
      // A server of the previous release still answers with its own columns.
      if (header.join() !== asked.join()) throw new Error("columns not served");
      return [
        [...columns.map(columnHeading), ...own.map((f) => f.label)],
        ...people.map((person) => {
          // The server marks a value a spreadsheet would take for a formula; here it is a text cell anyway.
          const value = (key: string) => (person[asked.indexOf(key)] ?? "").replace(/^'(?=[=+\-@])/, "");
          return [
            ...columns.map((c) => (c === "keep_until" ? day(value("exit_date") && retentionEnd(value("exit_date"))) : cell(c, value(c)))),
            ...own.map((f) => cell(f.value_type, value(`rf:${f.id}`))),
          ];
        }),
      ];
    },
  };
}
