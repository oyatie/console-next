// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { EMPLOYEE_STATUS, LIFECYCLE_EVENT, label, labeled } from "../../../lib/labels";
import { EMPLOYMENT_TYPES } from "../domain/register";

type Employee = components["schemas"]["Employee"];

/** The facts a transfer or promotion starts from, in the roster's words. */
const FACTS = [
  ["roster.columns.entity", (e: Employee) => e.company],
  ["people.field.workplace", (e: Employee) => e.worksite_name],
  ["people.field.unit", (e: Employee) => e.org_unit],
  ["people.col.position", (e: Employee) => e.position],
  ["empCard.f.grade", (e: Employee) => e.grade_label],
  ["bulkGrid.field.job", (e: Employee) => e.job],
  ["roster.columns.type", (e: Employee) => e.employment_type && label({ type: "employmentType", values: EMPLOYMENT_TYPES }, e.employment_type)],
  ["roster.columns.status", (e: Employee) => e.status && labeled(EMPLOYEE_STATUS, e.status).label],
  ["roster.columns.next", (e: Employee) => e.next_event && `${label(LIFECYCLE_EVENT, e.next_event.event_type)} ${fmtDate(e.next_event.effective_date)}`],
] as const;

/** Each fact that reads otherwise in `now` than in `was`, as "department: none → Sales". */
export const changesOf = (was: Employee, now: Employee) =>
  FACTS.map(([field, read]) => ({ field: t(field), before: read(was) || t("empCard.none"), after: read(now) || t("empCard.none") }))
    .filter((c) => c.before !== c.after)
    .map((c) => t("import.rows.change", c));

// Two departments may share a name.
const places = (e: Employee) => [e.legal_entity_id, e.workplace_id, e.org_unit_id].join();
/** Whether an order drafted from `was` would no longer start where the screen said; somebody no longer listed has moved too. */
export const hasMoved = (was: Employee | undefined, now: Employee | undefined) => !was || !now || places(was) !== places(now) || changesOf(was, now).length > 0;
