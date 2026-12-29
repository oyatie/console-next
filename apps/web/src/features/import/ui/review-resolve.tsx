// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { chunk } from "../../../lib/chunk-guard";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { LEAVE_TYPE } from "../../../lib/labels";
import { EnumCode } from "../../../ui/enum-value";
import { t } from "@console/i18n";
import { Link } from "@tanstack/react-router";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { Chip } from "../../../ui/chip";
import type { ImportDryRun, ImportRow, ReviewItem } from "../domain/contract";
import { heldAnswer, placeOf, repairableCellField, canRecordRowIdentifier, resolveKind, rowOf, soleCompanyCandidate } from "../domain/review";
import { asksExit } from "../domain/exit-cells";
import { withChoice, type Picks } from "../domain/steps";
import { choiceLabel, fieldLabel, itemValue, reviewReasonLabel, routeLabel, undatedOpening } from "../present";
import { PersonName } from "./person-name";
import s from "./import.module.css";

// The identity fields a person's card corrects (a registration number has its own screen).
const CORRECTABLE = new Set(["name", "birth_date", "hire_date"]);
const Identity = lazy(() => chunk(import("./resolve-controls")).then(m => ({ default: m.Identity })));
const ExcludeRow = lazy(() => chunk(import("./resolve-controls")).then(m => ({ default: m.ExcludeRow })));
const NumberAnswer = lazy(() => chunk(import("./resolve-controls")).then(m => ({ default: m.NumberAnswer })));
const ValuePick = lazy(() => chunk(import("./resolve-controls")).then(m => ({ default: m.ValuePick })));
const CellRepairControl = lazy(() => chunk(import("./resolve-controls")).then(m => ({ default: m.CellRepairControl })));
const ExitDates = lazy(() => chunk(import("./exit-cells")).then(m => ({ default: m.ExitDates })));
const RowIdentifierControl = lazy(() => chunk(import("./resolve-controls")).then(m => ({ default: m.RowIdentifierControl })));

/**
 * One needs-review item, opened: what it is and where, then the one control that answers it. A served choice is one
 * click (the dry run runs again at once); a person, a unit or a employee number is picked or typed; a refused row is fixed in the
 * file or left out with a reason; a sheet goes back to its column mapping; an item with nothing to answer says what
 * happens to it.
 */
export function ReviewResolve({ item, dry, picks, busy, onResolve, onSheets, onDryRun, onExpired }: {
  item: ReviewItem;
  dry: ImportDryRun;
  picks: Picks;
  busy: boolean;
  onResolve: (c: Picks) => void;
  onSheets: () => void;
  onDryRun?: (d: ImportDryRun) => void;
  onExpired?: () => void;
}) {
  const kind = resolveKind(item);
  const res = item.resolution;
  const row = rowOf(dry, item);
  const found = row?.employee_id ?? row?.candidates?.[0]?.employee_id;
  const held = heldAnswer(picks, item);
  const where = t("importReview.place", placeOf(item));
  const repairField = repairableCellField(item);
  const recordId = Boolean(onDryRun && canRecordRowIdentifier(item, row));
  // A company with one sure match is confirmed, not set up.
  const setup = soleCompanyCandidate(item) ? null
    : item.reason === "file_company_unknown" || item.reason === "company_unconfirmed" ? "company" : item.reason === "file_workplace_unknown" ? "workplace" : null;
  return (
    <section className={`${s.resolve} ${s.resolveCard}`} aria-labelledby="import-resolve" aria-busy={busy || undefined}>
      <div className="toolbar">
        <h3 id="import-resolve" className="toolbar__title" tabIndex={-1}>{reviewReasonLabel(item, row)}</h3>
        {item.blocking ? <Chip tone="danger">{t("importReview.blocking")}</Chip> : <Chip tone="neutral">{t("importReview.notBlocking")}</Chip>}
      </div>
      <p className="muted">
        {item.reason === "remembered" ? t("importReview.remembered.why") : item.reason === "auto_mapped" ? t("importReview.autoWhy") : where}
        {itemValue(item, row) != null && <> · {t("importReview.valueOf", { field: item.source_column ?? (item.field ? fieldLabel(item.field) : ""), value: itemValue(item, row) })}</>}
        {row && <> · <PersonName id={row.employee_id} name={row.name} /></>}
        {item.rows > 1 && item.reason !== "form_rows_unread" && <> · {t("importReview.rows", { count: item.rows })}</>}
      </p>
      {kind === "choices" && res && (
        <div className={s.choices} role="group" aria-label={t("importReview.choose", { value: item.value ?? "" })}>
          {res.choices.map((c) => (
            <ToggleButton key={c} pressed={held === c} disabled={busy} onClick={() => onResolve(withChoice(picks, res.decision as "status_map", res.key, c))}>
              {choiceLabel(res.decision, c)} {res.decision === "leave_type_map" && <EnumCode e={LEAVE_TYPE} value={c} />}
            </ToggleButton>
          ))}
        </div>
      )}
      <Suspense fallback={<Skeleton bones={["block"]} label={t("common.loading")} />}>
        {kind === "identity" && res && row && <Identity item={item} row={row} picks={picks} busy={busy} onResolve={onResolve} />}
        {/* A date against the stated employment status: either may be the wrong one. */}
        {row && onDryRun && asksExit(item, row) && (
          <ExitDates key={`${item.id}:exit`} row={row} runId={dry.run_id} picks={picks} busy={busy} onDryRun={onDryRun} onExpired={onExpired ?? (() => undefined)} />
        )}
        {kind === "cells" && row && repairField && repairField !== "exit_date" && onDryRun && (
          <CellRepairControl key={`${item.id}:${row.source_key}:${repairField}`} item={item} row={row} field={repairField} runId={dry.run_id} picks={picks} busy={busy} onDryRun={onDryRun} onExpired={onExpired ?? (() => undefined)} />
        )}
        {kind === "exclude" && res && row && (
          <>
            {repairField && repairField !== "exit_date" && onDryRun && (
              <CellRepairControl key={`${item.id}:${row.source_key}:${repairField}`} item={item} row={row} field={repairField} runId={dry.run_id} picks={picks} busy={busy} onDryRun={onDryRun} onExpired={onExpired ?? (() => undefined)} />
            )}
            <ExcludeRow item={item} row={row} picks={picks} busy={busy} onResolve={onResolve} />
          </>
        )}
        {recordId && row && onDryRun && (
          <RowIdentifierControl key={row.source_key} runId={dry.run_id} row={row} picks={picks} busy={busy} onDryRun={onDryRun} onExpired={onExpired ?? (() => undefined)} />
        )}
        {(kind === "company" || kind === "unit" || kind === "workplace" || kind === "type") && res && (
          <ValuePick kind={kind} text={res.key} item={item} picks={picks} busy={busy} onResolve={onResolve} />
        )}
        {kind === "number" && res && row && <NumberAnswer sourceKey={res.key} name={row.name} picks={picks} busy={busy} onResolve={onResolve} />}
      </Suspense>
      {/* After go-live a different name or date is the person's correction: open it beside this run. A refused row names
          nobody itself; the person its number found is its candidate. */}
      {item.reason === "identity_mismatch" && found && CORRECTABLE.has(item.field ?? "") && (
        <Toolbar>
          <Link to="/people/$id" params={{ id: found }} search={{ act: `fix:${item.field ?? ""}` }} target="_blank" rel="noopener noreferrer" className={buttonClass()}>
            {t("importReview.correctPerson")}
          </Link>
        </Toolbar>
      )}
      {kind === "info" && <p>{info(item, row)}</p>}
      {(kind === "mapping" || item.reason === "form_rows_unread") && <Button variant="primary" onClick={onSheets}>{t("importReview.toSheets")}</Button>}
      {/* Set up in another tab: this run stays open here and is checked again without a new upload. A row's company label
          may name an entity not set up yet, so it is offered there too. */}
      {setup && (
        <Toolbar>
          <Link to={setup === "company" ? "/org/entities/new" : "/org/entities"} target="_blank" rel="noopener noreferrer" className={buttonClass()}>
            {t(`importReview.setup.${setup}`)}
          </Link>
          <Button variant="primary" disabled={busy} onClick={() => onResolve(picks)}>{t("importReview.checkAgain")}</Button>
        </Toolbar>
      )}
    </section>
  );
}

/** What the parse left out, by reason: a row, a value a later import never brings, or one the person's card takes. */
const LEFT_OUT: Record<string, "not_imported" | "left_out" | "value_left_out" | "value_left_out_card"> = {
  name_missing: "not_imported", summary_row_skipped: "left_out", work_period_missing: "left_out",
  number_invalid: "value_left_out", phone_invalid: "value_left_out_card", fact_invalid: "value_left_out_card",
};

/** What happens to an item with nothing to answer: a difference another flow makes, an RRN that is set aside. */
function info(item: ReviewItem, row?: ImportRow) {
  const route = row?.deferred?.find((d) => d.field === item.field)?.route;
  if (undatedOpening(item, row)) return t("importReview.info.workplace_not_open_on_date_undated", { date: item.value ?? "" });
  if (item.reason === "workplace_not_open_on_date") return t("importReview.info.workplace_not_open_on_date", { date: item.value ?? "" });
  if (item.reason === "deferred_change" && route) return t("importReview.info.deferred", { route: routeLabel(route) });
  if (item.reason === "form_rows_unread") return t("importReview.info.form_rows_unread", { row: item.row ?? 1, count: item.rows });
  // Nothing is said as staged_fact_kept any more, but a file checked by the release before still shows it: its words may go one release after this.
  const own = (["rrn_unavailable", "rrn_invalid", "file_company_missing", "file_workplace_missing", "phone_unstored", "staged_fact_kept"] as const).find((r) => r === item.reason) ?? LEFT_OUT[item.reason];
  return t(own ? `importReview.info.${own}` : "importReview.info.other");
}
