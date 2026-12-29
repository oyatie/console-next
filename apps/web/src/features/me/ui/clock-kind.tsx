// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Chip } from "../../../ui/chip";
import type { OwnAttendanceRecord } from "../api";
import type { openClockIns } from "../domain/week";
import { stateText } from "../present";

/** What a clock record is, and on a clock-in still open or never closed, which of the two. */
export function ClockKind({ record, open }: { record: OwnAttendanceRecord; open: ReturnType<typeof openClockIns> }) {
  const state = open.get(record.id);
  return <>{t(`me.attendance.recordKind.${record.kind}`)}{state && <> <Chip tone={state === "WORKING" ? "ok" : "warn"}>{stateText(state)}</Chip></>}</>;
}
