// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Chip } from "../../../ui/chip";
import type { AttendancePlannedVsActual } from "../api";
import { duration, signedDuration } from "../domain/minutes";
import { provenanceLabel, varianceTone } from "../present";

export function PlannedVsActualCell({ pva }: { pva: AttendancePlannedVsActual }) {
  return (
    <div className="row" data-pva-cell="">
      <bdi className="num">
        {t("attendance.pva.pair", {
          actual: duration(pva.actual_worked_minutes),
          scheduled: duration(pva.scheduled_minutes),
        })}
      </bdi>
      <Chip tone={varianceTone(pva.variance_minutes)}>{signedDuration(pva.variance_minutes)}</Chip>
      <Chip tone="neutral">{provenanceLabel(pva.source_provenance)}</Chip>
    </div>
  );
}
