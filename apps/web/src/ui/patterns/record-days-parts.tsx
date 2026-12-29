// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import s from "./record-days-parts.module.css";

/** A padded band for a `Meter` with its ticks and legend beneath a section's `PaneHead`. */
export function RecordMeterBand({ children }: { children: ReactNode }) {
  return <div className={s.band}>{children}</div>;
}

/** The scale under a meter: its start, a threshold whose label ends under the cell it closes, and its end. */
export function RecordTicks({ start, threshold, end }: {
  start: ReactNode;
  threshold: { percent: number; label: ReactNode };
  end: ReactNode;
}) {
  return (
    <div className={s.ticks} aria-hidden="true">
      <bdi>{start}</bdi>
      <bdi className={s.threshold} ref={el => el?.style.setProperty("--at", `${threshold.percent}%`)}>{threshold.label}</bdi>
      <bdi>{end}</bdi>
    </div>
  );
}

/** Holds a grid or table of one person's days: narrow day columns, and rows marked `data-rest` or `data-today`. */
export function RecordDays({ children }: { children: ReactNode }) {
  return <div className={s.days}>{children}</div>;
}

/** What is happening now, among a month's marks: today's number (`date`), and the ring of a day still running. */
export function RecordNow({ date, children }: { date?: boolean; children: ReactNode }) {
  return <strong className={s.now} aria-current={date ? "date" : undefined}>{children}</strong>;
}

/** The key to a grid's marks: each mark as the grid draws it, beside its words. */
export function RecordMarkKey({ items }: { items: readonly { key: string; mark: ReactNode; text: ReactNode }[] }) {
  return (
    <ul className={s.key}>
      {items.map(item => <li key={item.key}><bdi aria-hidden="true">{item.mark}</bdi><bdi>{item.text}</bdi></li>)}
    </ul>
  );
}

export function RecordEvents({ children }: { children: ReactNode }) {
  return <ul className={s.events}>{children}</ul>;
}

/** One thing decided about a day: its title line with a status chip, then its facts and the reason given. */
export function RecordEvent({ title, amount, chip, refused, reason, children }: {
  title: ReactNode;
  amount?: ReactNode;
  chip: ReactNode;
  /** Draws the row as refused; the chip says so in words. */
  refused?: boolean;
  reason?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <li className={s.event} data-refused={refused || undefined}>
      <div className={s.eventHead}>
        <strong>{title}</strong>
        {amount && <bdi>{amount}</bdi>}
        {chip}
      </div>
      {children}
      {reason && <bdi className={s.reason}>{reason}</bdi>}
    </li>
  );
}
