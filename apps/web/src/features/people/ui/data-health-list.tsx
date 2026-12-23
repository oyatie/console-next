// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { Check, Upload } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { IMPORT_RUN_STATUS, label } from "../../../lib/labels";
import { shortMonthDay } from "../../../lib/pure/kst-day";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { DueCell } from "../../../ui/due-cell/due-cell";
import { EmptyState } from "../../../ui/empty-state";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { WorklistMeter, WorklistSubLabel } from "../../../ui/patterns/worklist-parts";
import { Table } from "../../../ui/table";
import { filledShare, rowKey, type HealthWork, type PeopleDataHealthResponse, type WorkRow } from "../domain/data-health";
import { healthBasis, healthField, healthStep } from "../present";
import s from "./data-health.module.css";

const people = (count: number) => t("dataHealth.people", { count });
const REVIEWED = new Set(["identity_review", "failed_action", "emergency_contact_pending"]);

/** A row of work, or the register's own line above the details it is missing. */
type Line = { row: WorkRow; at: number } | { register: number };

/** A detail of the register, under the register's own line. */
const child = (line: Line) => "row" in line && line.row.step === "REGISTER";

/** Missing details by due date, then those no step waits for: the register's with the share of people it is filled for. */
export function HealthList({ rows, work, total, selected, onOpen }: {
  rows: readonly WorkRow[];
  work: HealthWork;
  /** Everyone checked, whom a register detail is measured against. */
  total: number;
  selected?: string;
  /** Opens the first person of the row at `at`; `focus` when it was opened to be filled in. */
  onOpen: (at: number, focus: boolean) => void;
}) {
  const lines = rows.map((row, at) => ({ row, at }));
  const sent = work.rows.filter((row) => row.due_on).length;
  const cut = sent < work.dated_rows ? sent : 0;
  const dated = lines.filter(({ row }) => row.due_on);
  const undated: Line[] = lines.filter(({ row }) => !row.due_on);
  const register = lines.findIndex(({ row }) => row.step === "REGISTER");
  if (register >= 0) undated.unshift({ register });
  // The people are counted for the whole group; with some of its rows filtered out only the rows are.
  const heading = (title: string, count: number, who: number | false) => {
    const items = t("dataHealth.items", { count });
    return who === false ? `${title} ${items}` : t("dataHealth.list.group", { title, items, people: people(who) });
  };
  const groups = [
    { id: "dated", rows: dated as Line[], header: heading(t("dataHealth.stat.dated"), dated.length, dated.length === sent && work.dated) },
    { id: "undated", rows: undated, header: heading(t("dataHealth.stat.undated"), undated.filter((line) => !child(line)).length, rows.length - dated.length === work.rows.length - sent && work.undated) },
  ].filter((group) => group.rows.length > 0);
  const id = (line: Line) => ("register" in line ? "register" : rowKey(line.row));
  return (
    <RecordPaneSection title={t("dataHealth.list.title")} trailing={cut ? t("dataHealth.list.soonest", { shown: cut, total: work.dated_rows }) : undefined} padded={false}>
      {rows.length === 0 ? <EmptyState title={t("dataHealth.list.empty")} reason={null} /> : (
        <div className={s.list}><Table<Line>
          label={t("dataHealth.list.title")}
          density="compact"
          mobileLayout="compact"
          rows={[]}
          groups={groups}
          rowId={id}
          selected={selected}
          onSelect={(key) => onOpen(key === "register" ? register : rows.findIndex((row) => rowKey(row) === key), false)}
          columns={[
            { header: t("dataHealth.list.col.left"), card: "status", fit: true, cell: (line) => (child(line) ? null : <DueCell days={"row" in line ? line.row.due_in_days : null} />) },
            { header: t("dataHealth.list.col.due"), card: "omit", fit: true, cell: (line) => ("row" in line && line.row.due_on ? <bdi className="num" title={fmtDate(line.row.due_on)}>{shortMonthDay(line.row.due_on)}</bdi> : null) },
            { header: t("dataHealth.list.col.field"), card: "title", fit: true, cell: (line) => ("register" in line ? <b>{t("dataHealth.list.register")}</b> : child(line) ? <WorklistSubLabel>{healthField(line.row.field)}</WorklistSubLabel> : <b>{healthField(line.row.field)}</b>) },
            { header: t("dataHealth.list.col.people"), card: "fact", cell: (line) => <Who line={line} total={total} register={work.steps.find((x) => x.step === "REGISTER")?.people ?? 0} /> },
            { header: t("dataHealth.rail.steps"), card: "fact", fit: true, cell: (line) => ("register" in line ? t("dataHealth.step.REGISTER") : child(line) ? null : healthStep(line.row)) },
            { header: t("dataHealth.list.col.basis"), card: "omit", fit: true, cell: (line) => ("row" in line ? healthBasis(line.row) : null) },
            { header: t("dataHealth.list.col.legal"), card: "omit", fit: true, cell: (line) => ("register" in line || (line.row.statutory && !child(line)) ? <Chip tone="outline">{t("dataHealth.list.col.legal")}</Chip> : null) },
            {
              header: t("dataHealth.list.col.action"),
              card: "action",
              fit: true,
              cell: (line) => "register" in line ? (
                <Link to="/people" search={{ review: "register" }} className={`${buttonClass("secondary", { size: "sm" })} ${s.act}`}>{t("dataHealth.list.view", { people: people(work.steps.find((x) => x.step === "REGISTER")?.people ?? 0) })}</Link>
              ) : (
                <Button size="sm" variant={child(line) ? "ghost" : "secondary"} className={s.act} aria-label={`${healthField(line.row.field)} ${action(line.row)}`} onClick={() => onOpen(line.at, true)}>{action(line.row)}</Button>
              ),
            },
          ]}
        /></div>
      )}
    </RecordPaneSection>
  );
}

const action = (row: WorkRow) =>
  row.people_count > 1 ? t("dataHealth.list.view", { people: people(row.people_count) }) : t(REVIEWED.has(row.field) ? "dataHealth.list.review" : "dataHealth.list.fill");

function Who({ line, total, register }: { line: Line; total: number; register: number }) {
  if ("register" in line) return <>{people(register)}</>;
  const { row } = line;
  if (row.step === "REGISTER") {
    const share = filledShare(total, row.people_count);
    return (
      <div className={s.filled}>
        <b className="num">{people(row.people_count)}</b>
        {/* Only fixed-term people have a contract end, so a share of everyone would say nothing. */}
        {row.field !== "contractEnd" && <WorklistMeter value={total - row.people_count} max={total} label={healthField(row.field)} valueLabel={t("dataHealth.list.filled", { share })} />}
      </div>
    );
  }
  const who = `${row.first.name} ${row.first.employee_number ?? ""}`.trim();
  return <>{row.people_count > 1 ? t("dataHealth.list.others", { who, count: row.people_count - 1 }) : who}</>;
}

/** The details nobody is missing. */
export function CompleteBand({ fields }: { fields: readonly string[] }) {
  return (
    <RecordPaneSection title={t("dataHealth.complete.title", { items: t("dataHealth.items", { count: fields.length }) })}>
      <div className="row" role="list">
        {fields.map((field) => <b key={field} className="row t-sm" role="listitem"><Check size={13} className="t-ok" aria-hidden="true" />{healthField(field)}</b>)}
      </div>
    </RecordPaneSection>
  );
}

export function ImportBand({ run }: { run: NonNullable<PeopleDataHealthResponse["latest_import"]> }) {
  return (
    <RecordPaneSection
      title={<b className="row"><Upload size={13} aria-hidden="true" />{t("dataHealth.import.latest", { date: fmtDate(run.applied_at ?? run.created_at), status: label(IMPORT_RUN_STATUS, run.status) })} · {people(run.candidate_rows)}</b>}
      trailing={<Link to="/people/import" search={{ run: run.run_id }}>{t("dataHealth.import.open")}</Link>}
      padded={false}
    >
      {null}
    </RecordPaneSection>
  );
}
