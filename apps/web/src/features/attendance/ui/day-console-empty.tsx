// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { EmptyState } from "../../../ui/empty-state";

export function DayConsoleEmpty({
  filtered,
  onClear,
}: {
  filtered: boolean;
  onClear: () => void;
}) {
  if (filtered) {
    return (
      <EmptyState
        title={t("attendanceRecords.empty.filteredTitle")}
        reason={t("attendanceRecords.board.noIssues")}
        actions={<Button onClick={onClear}>{t("attendanceRecords.empty.clear")}</Button>}
      />
    );
  }
  return (
    <EmptyState
      title={t("attendanceRecords.empty.title")}
      reason={t("attendanceRecords.empty.reason")}
      actions={
        <Link to="/attendance" search={{ tab: "schedule" }} className={buttonClass("primary")}>
          {t("attendanceRecords.empty.toSchedule")}
        </Link>
      }
    />
  );
}
