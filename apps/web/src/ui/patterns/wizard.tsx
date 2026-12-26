// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryState } from "../../lib/react/query-state";
import type { ReadState } from "../../lib/react/query-view";
import { ActionBar } from "../action-bar/action-bar";
import { PatternShell } from "./pattern-shell";
import { shownSlot } from "./pattern-slot";
import type { WizardPatternProps } from "./wizard-contract";
import s from "./wizard.module.css";

// The docked foot's height, as --wizard-foot on the document: keyboard focus stops above the bar. A bar that grows over
// the end of the control in use (a refusal's line) scrolls the page until it is clear again. What runs on past the bar,
// a section taller than the page, stays where it is: a page never moves under somebody reading it.
const holdClear = (foot: HTMLDivElement | null) => {
  if (!foot) return;
  const root = document.documentElement.style;
  const ro = new ResizeObserver(() => {
    root.setProperty("--wizard-foot", `${foot.offsetHeight}px`);
    const inUse = document.activeElement;
    if (!inUse || foot.contains(inUse) || !foot.parentElement!.contains(inUse)) return;
    const [at, bar] = [inUse.getBoundingClientRect(), foot.getBoundingClientRect()];
    if (at.bottom > bar.top && at.bottom <= bar.bottom) inUse.scrollIntoView({ block: "nearest" });
  });
  ro.observe(foot);
  return () => { ro.disconnect(); root.removeProperty("--wizard-foot"); };
};

/**
 * Wizard (`P8`) arrangement: `PageHead`, optional `steps` bar (`StepLine`), primary step `body` with optional `aside`
 * reference column, and sticky or inline `ActionBar`. `foot` stands under the body, and after the aside in one column:
 * a list that is read late has its place there, where nothing below it can move.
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
      {shownSlot(foot) ? <div className={s.foot}>{foot}</div> : null}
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
            <div ref={stickyActions ? holdClear : undefined} className={s.actionWrap} data-pinned-bar={stickyActions || undefined}>
              <ActionBar consequence={consequence} notice={notice} actions={actions} sticky={stickyActions} />
            </div>
          ) : null}
        </div>
      )}
    </PatternShell>
  );
}
