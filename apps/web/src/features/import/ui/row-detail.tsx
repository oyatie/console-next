import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { LEAVE_TYPE } from "../../../lib/labels";
import { EnumCode } from "../../../ui/enum-value";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { heldTasks } from "../domain/changes";
import type { ImportRow } from "../domain/contract";
import { factText, fieldLabel, heldName, heldSides, leaveTypeLabel, outcomeLabel, refusalLabel, routeLabel } from "../present";
import s from "./import.module.css";

/**
 * One row's plan in full: why it is refused, what an update changes field by field, what an import never changes for
 * a person on file and which flow does it instead, the leave a new person comes in on, and names that placed nobody.
 */
export function RowDetail({ r, extra, toCreate = false }: { r: ImportRow; extra?: ReactNode; toCreate?: boolean }) {
  const leave = r.new_person?.leave;
  const tasks = heldTasks(r);
  // The roster facts the row records (nationality, visa status, dates, codes, qualifications), and the ones whose cell
  // the import could not read, which stay empty for a later fill.
  const facts = r.facts ?? [];
  const unread = r.facts_unread ?? [];
  // The home address, personal email and note: named, their values never sent.
  const staged = (r.staged_facts ?? []).filter((field) => !facts.some((c) => c.field === field));
  return (
    <section className={s.detail} aria-label={t("import.rows.detail", { sheet: r.sheet, row: r.row, name: r.name })}>
      <h3 className="toolbar__title">{t("import.rows.detail", { sheet: r.sheet, row: r.row, name: r.name })} · {outcomeLabel(r.outcome)}</h3>
      {extra}
      {r.outcome === "refused" && r.refusal_code && (
        <p className={s.issue}>{r.refusal_field ? t("import.rows.refused", { field: fieldLabel(r.refusal_field), why: refusalLabel(r.refusal_code) }) : refusalLabel(r.refusal_code)}</p>
      )}
      {(r.diff?.length ?? 0) > 0 && (
        <ul className={s.lines}>
          {r.diff!.map((c) => <li key={c.field}>{t("import.rows.change", { field: fieldLabel(c.field), before: factText(c.field, c.from), after: factText(c.field, c.to) })}</li>)}
        </ul>
      )}
      {facts.length + unread.length + staged.length > 0 && (
        <ul className={s.lines}>
          {facts.map((c) => <li key={c.field}>{t("import.rows.change", { field: fieldLabel(c.field), before: factText(c.field, c.from), after: factText(c.field, c.to) })}</li>)}
          {staged.map((field) => <li key={field}>{t("import.rows.staged", { field: fieldLabel(field) })}</li>)}
          {unread.map((field) => <li key={field} className={s.held}>{t("import.rows.factUnread", { field: fieldLabel(field) })}</li>)}
        </ul>
      )}
      {tasks.length > 0 && (
        <ul className={s.lines}>
          {tasks.map((h, at) => {
            const [before, after] = heldSides(h);
            return <li key={at} className={s.held}>{t("import.rows.held", { field: heldName(h), before, after, route: routeLabel(h.route) })}</li>;
          })}
          {r.employee_id && <li><Link to="/people/$id" params={{ id: r.employee_id }} target="_blank" rel="noopener noreferrer" className="link">{t("importChanges.openPerson")}</Link></li>}
        </ul>
      )}
      {leave && (
        <p>{t(leave.expected_return_date ? "import.rows.leave" : "import.rows.leaveOpen", { type: leaveTypeLabel(leave.leave_type), start: fmtDate(leave.start_date), end: fmtDate(leave.expected_return_date) })} <EnumCode e={LEAVE_TYPE} value={leave.leave_type} /></p>
      )}
      {r.new_person && r.new_person.employee_number == null && <p className={s.held}>{t("import.rows.unnumbered")}</p>}
      {r.unit_name && <p className={s.held}>{t(toCreate ? "import.rows.unitToCreate" : "import.rows.unitName", { name: r.unit_name })}</p>}
      {r.workplace_name && <p className={s.held}>{t("import.rows.workplaceName", { name: r.workplace_name })}</p>}
      {r.outcome === "excluded" && r.exclusion_code && <p>{t("import.rows.excluded")}</p>}
    </section>
  );
}
