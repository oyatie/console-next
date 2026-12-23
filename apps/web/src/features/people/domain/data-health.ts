// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import type { GridKey } from "./grid";

export type PeopleDataHealthResponse = components["schemas"]["PeopleDataHealthResponse"];
export type HealthWork = NonNullable<PeopleDataHealthResponse["work"]>;
export type WorkRow = HealthWork["rows"][number];
export type WorkStep = WorkRow["step"];

export const STEPS = ["ENROLMENT", "ATTENDANCE_CUTOFF", "PAYDAY", "CONTRACT_END", "REGISTER", "RECORD"] as const satisfies readonly WorkStep[];
export const STATUSES = ["ACTIVE", "ON_LEAVE", "PRE_HIRE"] as const;
export type HealthStatus = (typeof STATUSES)[number];

/** The group a pressed figure keeps in the list; none pressed keeps every group. */
export type Bucket = "overdue" | "week" | "dated" | "undated" | "complete";

/** One detail for one step on one day. Two insurers, or two pay groups, with the same day stay two rows. */
export const rowKey = (row: WorkRow) => [row.step, row.field, row.due_on ?? "", row.insurer ?? "", row.pay_group ?? "", row.pay_month ?? ""].join("|");

/** The rows a pressed figure counts, by the window the server counted them in. */
export const shownRows = (rows: readonly WorkRow[], bucket: Bucket | null) =>
  rows.filter((row) => bucket === null || (bucket === "dated" ? row.window !== "UNDATED" : row.window === bucket.toUpperCase()));

/** The record field a missing detail is saved in, for those one value fills. */
export const RECORD_FIELD = {
  birth: "birth_date", sex: "sex", address: "address", job: "job", hire: "hire_date", employment_type_missing: "employment_type",
  nationality_missing: "nationality", residence_missing: "residence_status",
} as const satisfies Record<string, GridKey>;
export const recordField = (field: string) => (field in RECORD_FIELD ? RECORD_FIELD[field as keyof typeof RECORD_FIELD] : undefined);

/** A new contract end is a renewal, which has its own sheet, checks and receipt on the card. */
export const renewed = (field: string) => field === "contractEnd" || field === "contract_ending";

/** The share filled, to one decimal and never rounded up to a whole that is not there. */
export const filledShare = (total: number, missing: number) =>
  total <= 0 || missing <= 0 ? 100 : Math.max(0, Math.floor(((total - missing) / total) * 1000) / 10);

/** Who is open in the pane: their row and place in it, so that filling the detail moves on to whoever takes that place. */
export type Opened = { key: string; at: number; person: string; row: number };

export const openAt = (rows: readonly WorkRow[], row: number, at = 0): Opened | null => {
  const found = rows[row];
  const person = found?.employee_ids[at];
  return found && person ? { key: rowKey(found), at, person, row } : null;
};

/**
 * The person to show now. The list drops people as their detail is filled: the next one has moved into the same place,
 * and once a row is done, the row after it has.
 */
export function current(rows: readonly WorkRow[], opened: Opened | null): Opened | null {
  if (!opened) return null;
  const row = rows.findIndex((r) => rowKey(r) === opened.key);
  if (row < 0) return openAt(rows, opened.row) ?? openAt(rows, 0);
  const ids = rows[row]!.employee_ids;
  const at = ids.indexOf(opened.person);
  return at >= 0 ? { ...opened, at, row } : openAt(rows, row, opened.at) ?? openAt(rows, row + 1) ?? openAt(rows, 0);
}

export const next = (rows: readonly WorkRow[], from: Opened): Opened | null => openAt(rows, from.row, from.at + 1) ?? openAt(rows, from.row + 1);
