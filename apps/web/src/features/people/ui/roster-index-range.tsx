// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Widest } from "../../../ui/widest/widest";

/**
 * The roster index bar's range readout, flush to the pager. Its place is held from the bar's first draw, before the list's
 * first page: drawn only with the page, it widened the bar's end group, and in a list column too narrow for the letters,
 * the readout and the pager on one line (the record pane open at 1280 px) it dropped the pager onto a second line.
 */
export function RosterIndexRange({ start, end, total, shown }: { start: number; end: number; total: number; shown: boolean }) {
  // shortcut: a total past 9,999 still widens the held place when it arrives; hold more digits if such rosters show in narrow columns.
  const held = Math.max(total, 9_999);
  return (
    <Widest align="end" widest={t("people.index.range", { start: held, end: held, total: held })}>
      {shown ? t("people.index.range", { start, end, total }) : null}
    </Widest>
  );
}
