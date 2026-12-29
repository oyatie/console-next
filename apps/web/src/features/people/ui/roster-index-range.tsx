// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { HeldCount, Widest } from "../../../ui/widest/widest";

/**
 * The roster index bar's count: how many people the filter holds. The list reads on as it is scrolled, so there is no
 * loaded range or pager to show. Its place is held from the bar's first draw, before the list's first page: drawn only
 * with the page, it widened the bar's end group and could drop it onto a second line in a narrow list column.
 */
export function RosterIndexTotal({ total, shown }: { total: number; shown: boolean }) {
  // shortcut: a total past 99,999 still widens the held place when it arrives; hold more digits if such rosters appear.
  const held = Math.max(total, 99_999);
  return (
    <Widest align="end" widest={t("people.index.total", { total: held })}>
      {shown ? <HeldCount n={total} text={t("people.index.total", { total })} /> : null}
    </Widest>
  );
}
