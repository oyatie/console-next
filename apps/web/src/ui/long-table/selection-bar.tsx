// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, type ReactNode } from "react";
import { Button } from "react-aria-components";
import { t } from "@console/i18n";
import { useDockClearance } from "../status-dock/dock";
import css from "./long-table.module.css";
import { ALL_MATCHING, NO_SELECTION, selectionCount, type Selection } from "./selection";

/**
 * The selected count, the explicit select-all-matching action (or why not), the caller's actions, and how to clear. It lies
 * under the rows: above them it pushed them down with the first tick, and the second landed on the next person.
 */
export function SelectionBar({
  sel,
  loaded,
  total,
  hasMore,
  actions,
  unit,
  onChange,
  stays,
}: {
  sel: Selection;
  loaded: number;
  total?: number;
  hasMore: boolean;
  actions?: ReactNode;
  unit: string;
  onChange: (s: Selection) => void;
  /** With nothing selected too: going, it would give its height back to the rows, and a list scrolled to its end moves down by it. */
  stays: boolean;
}) {
  const count = selectionCount(sel, total ?? loaded);
  const bar = useRef<HTMLDivElement>(null);
  // A receipt in the dock lies above the bar, not over its buttons.
  useDockClearance(bar, count > 0 || stays);
  if (count === 0 && !stays) return null;
  const offerAll = sel.kind === "ids" && hasMore && total !== undefined && sel.ids.size === loaded && total > loaded;
  return (
    <div ref={bar} className={css.selection} data-selection-bar="">
      <span role="status">
        {sel.kind === "all"
          ? t("uiLongTable.selection.all", { count, excluded: sel.excluded.size, unit })
          : t("uiLongTable.selection.ids", { count, unit })}
      </span>
      {offerAll && <Button className="btn btn--ghost" onPress={() => onChange(ALL_MATCHING)}>{t("uiLongTable.selection.selectAll", { total, unit })}</Button>}
      {count > 0 && <>
        {actions}
        <Button className="btn btn--ghost" onPress={() => onChange(NO_SELECTION)}>{t("uiLongTable.selection.clear")}</Button>
      </>}
    </div>
  );
}
