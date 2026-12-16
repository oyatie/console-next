// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { AlertTriangle, Ban, Check, Circle } from "lucide-react";
import { Button } from "../button/button";
import { KeyValue, StatRow, type KeyValueItem, type StatRowItem } from "../key-value/key-value";
import type { SetupState } from "./setup-rail";
import s from "./setup-board.module.css";

const ICON = { todo: Circle, done: Check, attention: AlertTriangle, blocked: Ban } as const;

/** A step's state as one icon of one size, so a step changing state never moves what sits after it. */
function StateIcon({ state }: { state: SetupState }) {
  const Icon = ICON[state] ?? Circle;
  return <Icon size={12} strokeWidth={state === "done" ? 3 : 2} aria-hidden />;
}

/** A step's state in a table cell: its icon and its word. */
export function SetupStateCell({ state, label }: { state: SetupState; label: string }) {
  return <span className={s.state} data-step-state={state}><StateIcon state={state} />{label}</span>;
}

/** One step of the progress band: `held` names it (the viewer's current step), `open` marks the one whose pane shows. */
type SetupJump = { key: string; n: number; title: string; label: string; state: SetupState; held: boolean; open: boolean };

/**
 * The setup board's progress band (setup board, worklist pattern): the heading and its done-of-total progress, one
 * jump per step in order, and the counts beside them. Every jump is one icon and one width in every state, and only the
 * held step is named, so a colleague's change re-draws the band in place.
 */
export function SetupProgress({ id, title, done, total, progress, jumps, onJump, figures }: {
  id: string; title: string; done: number; total: number; progress: string;
  jumps: readonly SetupJump[]; onJump: (key: string) => void; figures?: readonly StatRowItem[];
}) {
  return (
    <div className={s.band}>
      <div className={s.progress}>
        <h2 id={id} className={s.title}>{title}</h2>
        <span className={s.count} role="progressbar" aria-labelledby={id} aria-valuemin={0} aria-valuenow={done} aria-valuemax={total} aria-valuetext={progress}>{progress}</span>
        <ol className={s.jumps}>
          {jumps.map((j) => (
            <li key={j.key}>
              <Button size="sm" className={s.jump} data-state={j.state} data-held={j.held || undefined} data-open={j.open || undefined} aria-current={j.held ? "step" : undefined} aria-label={j.label} onClick={() => onJump(j.key)}>
                <StateIcon state={j.state} />
                <span aria-hidden>{j.n}{j.held ? ` ${j.title}` : ""}</span>
              </Button>
            </li>
          ))}
        </ol>
      </div>
      {figures && <StatRow items={figures} />}
    </div>
  );
}

/** The class that lays the steps table out: one line per row and a fixed share per column, whatever a cell holds. */
// eslint-disable-next-line react/only-export-components -- the steps table is the shared Table with this layout class.
export const setupStepsTable = s.steps!;

/**
 * An open step's pane: its other ways first, then facts that keep their rows, then notes and the list of what holds it.
 * A colleague's change re-draws text under the ways, never moving them.
 */
export function SetupStepBody({ waysLabel, ways, facts, notes, list }: {
  waysLabel: string; ways: readonly ReactNode[]; facts: readonly KeyValueItem[]; notes: readonly string[]; list?: ReactNode;
}) {
  return (
    <div className={s.pane}>
      {ways.length > 0 && <section aria-label={waysLabel} className={s.ways}>
        <h3 className={s.subhead}>{waysLabel}</h3>
        <div className="row wrap">{ways}</div>
      </section>}
      <KeyValue items={facts} />
      {notes.map((n) => <p key={n} className={s.note}>{n}</p>)}
      {list}
    </div>
  );
}

/** The pane's footer: what a press there refused, over a later or skip choice and the step's one primary across the rest. */
export function SetupStepFooter({ error, children }: { error?: ReactNode; children: ReactNode }) {
  return <div className={s.foot}>{error}<div className={s.footer}>{children}</div></div>;
}
