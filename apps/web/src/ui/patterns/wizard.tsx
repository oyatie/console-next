// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryState } from "../../lib/react/query-state";
import type { ReadState } from "../../lib/react/query-view";
import { ActionBar } from "../action-bar/action-bar";
import { PatternShell } from "./pattern-shell";
import { shownSlot } from "./pattern-slot";
import type { WizardPatternProps } from "./wizard-contract";
import s from "./wizard.module.css";

/**
 * Wizard (`P8`) arrangement: `PageHead`, optional `steps` bar (`StepLine`), primary step `body` with optional `aside`
 * reference column, and sticky or inline `ActionBar`.
 */
/** The frame's own read when `frameFirst` draws it before the step's read lands. */
const FRAME: ReadState = { isPending: false, error: null, data: true, refetch: () => undefined };

export function WizardPattern({
  q,
  head,
  tabs,
  steps,
  notes,
  body,
  aside,
  asideLabel,
  consequence,
  notice,
  actions,
  stickyActions = true,
  frameFirst = false,
  foot,
  facts: _facts,
  overlays,
  statusSegments,
  keepOnLoss,
  back,
  own,
}: WizardPatternProps) {
  const hasAside = shownSlot(aside);
  const workspace = (
    <div className={s.workspace} data-has-aside={hasAside || undefined}>
      <div className={s.mainCol}>
        {notes}
        <div className={s.body}>{body}</div>
        {foot}
      </div>
      {hasAside ? (
        asideLabel ? (
          <aside className={s.asideCol} aria-label={asideLabel}>
            {aside}
          </aside>
        ) : (
          <div className={s.asideCol}>{aside}</div>
        )
      ) : null}
    </div>
  );
  return (
    <PatternShell
      pattern="wizard"
      floorplan="P-04"
      q={frameFirst ? FRAME : q}
      head={head}
      tabs={tabs}
      overlays={overlays}
      queryLayout="form"
      statusSegments={statusSegments}
      keepOnLoss={keepOnLoss}
      back={back}
      own={own}
    >
      {() => (
        <div className={s.shell}>
          {shownSlot(steps) ? <div className={s.stepsBar}>{steps}</div> : null}
          {frameFirst ? <QueryState q={q} layout="form" keepOnLoss={keepOnLoss} back={back} own={own}>{() => workspace}</QueryState> : workspace}
          {shownSlot(actions) || shownSlot(consequence) || shownSlot(notice) ? (
            <div className={s.actionWrap}>
              <ActionBar consequence={consequence} notice={notice} actions={actions} sticky={stickyActions} />
            </div>
          ) : null}
        </div>
      )}
    </PatternShell>
  );
}
