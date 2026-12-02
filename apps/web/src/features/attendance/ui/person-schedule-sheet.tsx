// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { ReadInSheet } from "../../../ui/sheet/read-in-sheet";
import { patternsQuery } from "../api";
import { refusalText } from "../present";
import { AssignSheet, type AssignTarget } from "./assign-sheet";
import { PatternSheet } from "./pattern-sheet";

/**
 * Both records views use the same assignment flow, including the first work pattern. It is mounted with a page's
 * overlays, in the page's flow, so the patterns read waits inside a sheet: a placeholder in the page would push it
 * down, then drop it back when the answer opens the sheet.
 */
export function PersonScheduleSheet({ target, onClose, onAssigned }: { target: AssignTarget; onClose: () => void; onAssigned: (message: string) => void }) {
  const patterns = useQuery(patternsQuery());
  return (
    <ReadInSheet q={patterns} title={t("attendanceSchedule.assign.title")} onClose={onClose} own={refusalText}>
      {(list) => list.items.some((p) => p.status === "ACTIVE") ? (
        <AssignSheet targets={[target]} patterns={list.items} onClose={onClose} onAssigned={(_, message) => onAssigned(message)} />
      ) : (
        <PatternSheet open onClose={onClose} onAdded={() => void patterns.refetch()} />
      )}
    </ReadInSheet>
  );
}
