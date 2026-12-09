// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import type { SidePaneSpec } from "../../../ui/pane-grid/pane-grid-side";
import type { BoardRow } from "../api";
import { dayPaneHead, monthText, type DayDockMode } from "../present";
import { DayOpenPaneBody, DaySavePaneBody } from "./day-console-rail";
import type { useDrafts } from "./use-drafts";

export function buildDayRecordPane({
  save,
  open,
  drafts,
  store,
  rows,
  kindOf,
  date,
  onCloseSave,
  onCloseOpen,
  onModeChange,
  onSetNote,
}: {
  save: boolean;
  open: { id: string; own: boolean; mode: DayDockMode } | null;
  drafts: number;
  store: ReturnType<typeof useDrafts>;
  rows: readonly BoardRow[];
  kindOf: (key: string) => string | undefined;
  date: string;
  onCloseSave: () => void;
  onCloseOpen: () => void;
  onModeChange: (mode: DayDockMode) => void;
  onSetNote: (note: string | null) => void;
}): SidePaneSpec | null {
  if (save) {
    return {
      id: "day-save",
      label: t("attendanceRecords.save.title", { count: drafts }),
      title: t("attendanceRecords.save.title", { count: drafts }),
      meta: monthText(date.slice(0, 7)),
      onClose: onCloseSave,
      children: (
        <DaySavePaneBody
          drafts={store.drafts}
          rows={rows}
          kindOf={kindOf}
          month={date.slice(0, 7)}
          onClose={onCloseSave}
          onSaved={(r, keys) => {
            store.saved(keys);
            onCloseSave();
            onSetNote(t("attendanceRecords.receipt.saved", { saved: r.saved, opens: r.opens.blocking + r.opens.decision }));
          }}
        />
      ),
    };
  }
  if (!open) return null;
  return {
    id: open.id,
    ...dayPaneHead(open.mode, date, rows.find(r => r.employee_id === open.id)),
    onClose: onCloseOpen,
    children: (
      <DayOpenPaneBody
        employeeId={open.id}
        date={date}
        own={open.own}
        mode={open.mode}
        onModeChange={onModeChange}
        onClose={onCloseOpen}
        onSetNote={onSetNote}
      />
    ),
  };
}
