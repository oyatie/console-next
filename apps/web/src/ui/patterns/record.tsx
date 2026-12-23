// SPDX-License-Identifier: LicenseRef-Proprietary
import { Band } from "../band/band";
import { shown } from "../shown";
import { PatternShell } from "./pattern-shell";
import type { RecordProps } from "./record-contract";
import s from "./record.module.css";

// The sticky nav's height, as --record-sticky on its container: jumped-to sections and keyboard focus stop below it.
const holdClear = (bar: HTMLDivElement | null) => {
  if (!bar) return;
  const host = bar.parentElement;
  const ro = new ResizeObserver(() => host?.style.setProperty("--record-sticky", `${bar.offsetHeight + 16}px`));
  ro.observe(bar);
  // A record that drops its nav (another tab) gives its sections back their own margin.
  return () => { ro.disconnect(); host?.style.removeProperty("--record-sticky"); };
};

/**
 * Record (`P3`) arrangement: `PageHead`, optional sticky `secNav`, optional `summary` and `strip`, ordered `sections`,
 * and an optional sticky right-hand `spine` timeline.
 */
export function RecordPattern({
  q,
  head,
  tabs,
  secNav,
  notes,
  summary,
  strip,
  sections,
  spine,
  foot,
  facts: _facts,
  overlays,
  statusSegments,
  keepOnLoss,
  back,
  own,
  removed,
}: RecordProps) {
  const hasSpine = shown(spine);
  return (
    <PatternShell
      pattern="record"
      floorplan="P-02"
      q={q}
      head={head}
      tabs={tabs}
      overlays={overlays}
      queryLayout="record"
      statusSegments={statusSegments}
      keepOnLoss={keepOnLoss}
      back={back}
      own={own}
      removed={removed}
    >
      {() => (
        <>
          {shown(secNav) ? <div ref={holdClear} className={s.secNavBar} data-pinned-bar>{secNav}</div> : null}
          {shown(summary) ? <Band>{summary}</Band> : null}
          <div className={s.body} data-has-spine={hasSpine || undefined}>
            <div className={s.main}>
              {notes}
              {shown(strip) ? <div className={s.strip}>{strip}</div> : null}
              <div className={s.sections}>{sections}</div>
              {foot}
            </div>
            {hasSpine ? <div className={s.spineCol}>{spine}</div> : null}
          </div>
        </>
      )}
    </PatternShell>
  );
}
