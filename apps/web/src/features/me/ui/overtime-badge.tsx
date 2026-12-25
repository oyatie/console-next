// SPDX-License-Identifier: LicenseRef-Proprietary
import { GridCellBadge } from "../../../ui/person-day-grid/person-day-grid";
import type { OvertimeMark } from "../present";

/** A day's overtime as the month and the week print it; refused hours are struck through. */
export function OvertimeBadge({ mark: { tone, text } }: { mark: Pick<OvertimeMark, "tone" | "text"> }) {
  return tone === "refused"
    ? <GridCellBadge tone="absent"><s>{text}</s></GridCellBadge>
    : <GridCellBadge tone={tone}>{text}</GridCellBadge>;
}
