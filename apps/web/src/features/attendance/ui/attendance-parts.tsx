// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps, ReactNode } from "react";
import { t } from "@console/i18n";
import { part } from "../../../lib/react/part";
import { Button } from "../../../ui/button/button";
import { DockSheet } from "../../../ui/dock-sheet/dock-sheet";
import { Sheet } from "../../../ui/sheet/sheet";
import { MonthGridPaneBody } from "../../../ui/patterns/month-grid-parts";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { dateText, monthText } from "../present";
import s from "./records.module.css";

// What opens over or beside the month and the day: no page draws it first, so none waits for its script.
const DayPart = part(() => import("./day-dock").then((m) => m.DayDock));
const SavePart = part(() => import("./save-dock").then((m) => m.SaveDock));
// oxlint-disable-next-line react/only-export-components -- The pages that open these fetch them while they are idle.
export const parts = [DayPart.ahead, SavePart.ahead];

export function DayDock(p: Omit<ComponentProps<typeof DayPart>, "frame">) {
  return <DayPart {...p} frame={<Frame variant={p.variant} title={t("attendanceRecords.day.title", { date: dateText(p.date) })} foot={t("attendanceRecords.recognition.basis")} onClose={p.onClose} />} />;
}

export function SaveDock(p: Omit<ComponentProps<typeof SavePart>, "frame">) {
  const count = Object.keys(p.drafts).length;
  return count ? <SavePart {...p} frame={<Frame variant={p.variant} kicker={monthText(p.month)} title={t("attendanceRecords.save.title", { count })} foot={t("attendanceRecords.save.consequence", { month: monthText(p.month) })} onClose={p.onClose} />} /> : null;
}

/** The pane or the sheet as it stands while it reads, with its way out: what comes takes its place without moving it. */
export function Frame({ variant = "dock", kicker, title, foot, onClose }: { variant?: "dock" | "pane" | "sheet"; kicker?: ReactNode; title: string; foot: ReactNode; onClose: () => void }) {
  const close = <Button onClick={onClose}>{t("attendance.close")}</Button>;
  const body = <Skeleton bones={["title", "row", "row", "row"]} label={t("common.loading")} />;
  if (variant === "pane") return <MonthGridPaneBody footer={<><div className="t-xs muted">{foot}</div><div className={s.dayActions}>{close}</div></>}>{body}</MonthGridPaneBody>;
  const Beside = variant === "dock" ? DockSheet : Sheet;
  return <Beside open kicker={kicker} title={title} onClose={onClose} consequence={foot} actions={close}>{body}</Beside>;
}
