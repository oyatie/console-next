// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { modHint } from "../../../lib/mod-hint";
import { CommandError } from "../../../lib/react/command-error";
import { failureText } from "../../../lib/refusal";
import type { ReadState } from "../../../lib/react/query-view";
import { BulkJobRefused } from "../../../reference/bulk-job/ui/bulk-job-refused";
import { codeOf } from "../../../reference/crud/present";
import { Button } from "../../../ui/button/button";
import { Kbd } from "../../../ui/kbd/kbd";
import { Crumbs } from "../../../ui/page-head/crumbs";
import { PhaseLine } from "../../../ui/page-head/phase-line";
import { WizardPattern } from "../../../ui/patterns/wizard";
import type { PathOption } from "../../../ui/path-picker/path-picker";
import type { CarryKey } from "../domain/register";
import { RegisterDup } from "./register-dup";
import { RegisterError } from "./register-error";
import { RegisterModes } from "./register-modes";
import { RegisterToast } from "./register-toast";
import { RunCarry } from "./register-run-carry";
import { RunTable, type RunRow } from "./register-run-table";
import { focusFirstInput } from "./use-register-focus";
import { useNamePaste } from "./use-name-paste";
import type { RegisterForm } from "./use-register-form";
import s from "./register-run.module.css";

export function RegisterRunConsole({
  q,
  form: f,
  onFocus,
  whenQuiet,
  title,
  liveCount,
  hireText,
  onHire,
  carry,
  onCarry,
  rows,
  showAll,
  onShowAll,
  places,
  carried,
  undoError,
  undoing,
  onUndoRow,
  onUndone,
  onUndoAll,
  onSave,
}: {
  q: ReadState;
  form: RegisterForm;
  onFocus: () => void;
  whenQuiet: (focus: () => void) => () => void;
  title: string;
  liveCount: number;
  hireText: string;
  onHire: (text: string) => void;
  carry: ReadonlySet<CarryKey>;
  onCarry: (next: ReadonlySet<CarryKey>) => void;
  rows: readonly RunRow[];
  showAll: boolean;
  onShowAll: () => void;
  places: readonly PathOption[];
  carried: (k: CarryKey) => boolean;
  undoError: unknown;
  undoing: boolean;
  onUndoRow: (r: RunRow) => void;
  /** Someone undone on their receipt. */
  onUndone: (id: string) => void;
  onUndoAll: () => void;
  onSave: (finish: boolean) => void;
}) {
  const { body, d, set, setup, tried, gaps, cands, reg } = f;
  const unit = f.place?.unit;
  // The server deletes a registration made in setup for whoever edits the whole tenant.
  const undoable = setup && f.tenantWide;
  const left = rows.flatMap((r) => (r.refused ? [{ id: r.id, name: r.name, code: codeOf(r.refused), message: failureText(r.refused) }] : []));
  // Held while a person is sent, and while what became of them is unknown.
  const held = reg.isPending || undefined;
  const drawn = q.data !== undefined;
  useEffect(() => { if (drawn) return whenQuiet(() => focusFirstInput(body)); }, [drawn, body, whenQuiet]);
  const { field, pasted } = useNamePaste();
  const actions: ReactNode = (
    <>
      {liveCount > 0 && (
        <Button disabled={held} onClick={() => onSave(true)}>
          {t("register.run.finish")}
          <Kbd keys={modHint("⇧↵")} />
        </Button>
      )}
      <Button variant="primary" aria-disabled={f.incomplete} disabled={held} aria-label={t("register.run.save")} onClick={() => onSave(false)}>
        {t("register.run.submit")}
        <Kbd keys={modHint("↵")} />
      </Button>
    </>
  );

  return (
    <WizardPattern
      q={q}
      back={{ to: "/people", label: t("people.title") }}
      head={{
        title: t("register.run.title"), recordTitle: title,
        crumbs: <Crumbs items={[<Link key="people" to="/people" search={{}}>{t("people.title")}</Link>]} current={t("register.run.crumb")} />,
        filters: <RegisterModes current="run" />,
        meta: <PhaseLine phase={setup ? "setup" : "operating"}>{t(setup ? "register.run.phaseSetup" : "register.run.phaseOp")}</PhaseLine>,
        tools: (
          <>
            <bdi className={s.sum} role="status">
              {t("register.run.sum", { n: liveCount })}
              {unit ? <> · {t("register.run.unitNow", { unit: unit.name, count: unit.headcount })}</> : null}
            </bdi>
            {undoable && liveCount > 1 && <Button size="sm" variant="ghost" aria-disabled={undoing || undefined} onClick={() => !undoing && onUndoAll()}>{t("register.run.undoAll", { n: liveCount })}</Button>}
          </>
        ),
      }}
      notes={<RunCarry d={d} carry={carry} onCarry={onCarry} placeName={unit?.name ?? ""} consoleMode />}
      body={
        <div className={s.main} ref={body} onFocusCapture={onFocus}>
          {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Horizontal scroll region needs keyboard access. */}
          <div className={s.wrap} tabIndex={0} inert={held} role="region" aria-label={t("register.run.title")}>
            <RunTable
              rows={rows}
              showAll={showAll}
              onShowAll={onShowAll}
              d={d}
              set={set}
              nameField={field}
              hireText={hireText}
              onHire={onHire}
              today={f.today}
              places={places}
              carried={carried}
              invalid={f.shown}
              undoable={undoable}
              onUndo={onUndoRow}
            />
          </div>
          {pasted && <div role="alert" className={s.folded}>{pasted}</div>}
          {cands.length > 0 && <div inert={held}><RegisterDup mine={f.mine} candidates={cands} places={f.options} pick={f.pick} onPick={f.setPick} tried={tried} /></div>}
          <RegisterToast onUndone={onUndone} />
        </div>
      }
      notice={
        <>
          {(f.hireRefusal || (tried && gaps.length > 0)) && (
            <div role="alert" className={s.err}>
              {f.hireRefusal ?? t("register.foot.errors", { n: gaps.length, list: gaps.map((x) => t(`register.field.${x}`)).join(" · ") })}
            </div>
          )}
          {reg.error && !f.openingRefused && (cands.length === 0 || reg.isChecking) ? <RegisterError form={f} /> : null}
          <CommandError error={undoError} />
          {left.length > 0 && <div role="alert"><BulkJobRefused refused={left} total={left.length} copy="crud.bulkCancel" /></div>}
        </>
      }
      actions={actions}
      statusSegments={[
        { id: "scope", tone: "strong", content: t("register.run.crumb") },
        { id: "count", content: t("register.run.sum", { n: liveCount }) },
      ]}
    />
  );
}
