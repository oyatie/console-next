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
import { filledShare, renewed, rowKey, type Bucket, type HealthWork, type PeopleDataHealthResponse, type WorkRow } from "../domain/data-health";
import { healthBasis, healthField, healthStep } from "../present";
import s from "./data-health.module.css";

const people = (count: number) => t("dataHealth.people", { count });
const REVIEWED = new Set(["identity_review", "failed_action", "emergency_contact_pending"]);

/** A row of work, or the register's own line above the details it is missing. */
type Line = { row: WorkRow; at: number } | { register: number };

/** A detail of the register, under the register's own line. */
const child = (line: Line) => "row" in line && line.row.step === "REGISTER";

/** Missing details by due date, then those no step waits for: the register's with the share of people it is filled for. */
export function HealthList({ rows, work, bucket, total, selected, onOpen }: {
  /** The rows of `work` in `bucket`. */
  rows: readonly WorkRow[];
  work: HealthWork;
  bucket: Bucket | null;
  /** Everyone checked, whom a register detail is measured against. */
  total: number;
  selected?: string;
  /** Opens the first person of the row at `at`; `focus` when it was opened to be filled in. */
  onOpen: (at: number, focus: boolean) => void;
}) {
  const lines = rows.map((row, at) => ({ row, at }));
  const dated = lines.filter(({ row }) => row.window !== "UNDATED");
  const undated: Line[] = lines.filter(({ row }) => row.window === "UNDATED");
  const register = lines.findIndex(({ row }) => row.step === "REGISTER");
  if (register >= 0) undated.unshift({ register });
  // The figure pressed heads the rows it counts.
  const window = bucket === "overdue" || bucket === "week" ? bucket : "dated";
  const heading = (key: "overdue" | "week" | "dated" | "undated") =>
    t("dataHealth.list.group", { title: t(`dataHealth.stat.${key}`), items: t("dataHealth.items", { count: work[key].rows }), people: people(work[key].people) });
  const groups = [
    { id: "dated", rows: dated as Line[], header: heading(window) },
    { id: "undated", rows: undated, header: heading("undated") },
  ].filter((group) => group.rows.length > 0);
  const cut = dated.length > 0 && dated.length < work[window].rows;
  const id = (line: Line) => ("register" in line ? "register" : rowKey(line.row));
  return (
    <RecordPaneSection title={t("dataHealth.list.title")} trailing={cut ? t("dataHealth.list.soonest", { shown: dated.length, total: work[window].rows }) : undefined} padded={false}>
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
            { header: t("dataHealth.list.col.field"), card: "title", fit: true, cell: (line) => ("register" in line ? <b>{t("dataHealth.list.register")}</b> : child(line) ? <WorklistSubLabel>{healthField(line.row.field)}</WorklistSubLabel> : <><b>{healthField(line.row.field)}</b> <bdi className={s.cardStep}>{healthStep(line.row)}</bdi></>) },
            { header: t("dataHealth.list.col.people"), card: "fact", cell: (line) => <Who line={line} total={total} register={work.steps.find((x) => x.step === "REGISTER")?.people ?? 0} /> },
            { header: t("dataHealth.rail.steps"), card: "omit", fit: true, cell: (line) => ("register" in line ? t("dataHealth.step.REGISTER") : child(line) ? null : healthStep(line.row)) },
            { header: t("dataHealth.list.col.basis"), card: "omit", fit: true, cell: (line) => ("row" in line ? healthBasis(line.row) : null) },
            { header: t("dataHealth.list.col.legal"), card: "omit", fit: true, cell: (line) => ("register" in line || (line.row.statutory && !child(line)) ? <Chip tone="outline">{t("dataHealth.list.col.legal")}</Chip> : null) },
            {
              header: t("dataHealth.list.col.action"),
              card: "action",
              fit: true,
              cell: (line) => "register" in line ? (
                <Link to="/people" search={{ review: "register" }} className={`${buttonClass("secondary", { size: "sm" })} ${s.act}`}>{t("dataHealth.list.view", { people: people(work.steps.find((x) => x.step === "REGISTER")?.people ?? 0) })}</Link>
              ) : <Act row={line.row} onOpen={() => onOpen(line.at, true)} />,
            },
          ]}
        /></div>
      )}
    </RecordPaneSection>
  );
}

/** What the row leads to: the renewal of one contract, one detail to fill, or a look at whoever is missing it. */
function Act({ row, onOpen }: { row: WorkRow; onOpen: () => void }) {
  const one = row.people_count === 1;
  const recordable = one && row.recordable_ids.length > 0;
  const text = one && REVIEWED.has(row.field) ? t("dataHealth.list.review")
    : !recordable ? t("dataHealth.list.view", { people: people(row.people_count) })
    : t(renewed(row.field) ? "dataHealth.pane.renew" : "dataHealth.list.fill");
  const variant = row.step === "REGISTER" ? "ghost" : "secondary";
  const name = `${healthField(row.field)} ${text}`;
  return recordable && renewed(row.field)
    ? <Link to="/people/$id" params={{ id: row.first.employee_id }} search={{ act: "CONTRACT_RENEWAL" }} className={`${buttonClass(variant, { size: "sm" })} ${s.act}`} aria-label={name}>{text}</Link>
    : <Button size="sm" variant={variant} className={s.act} aria-label={name} onClick={onOpen}>{text}</Button>;
}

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
