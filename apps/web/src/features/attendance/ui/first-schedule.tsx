// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { REFUSED_BEFORE_WRITE, useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { commitLabel } from "../../../ui/composer/actions";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { listPatterns, treeQuery } from "../api";
import { monthDates } from "../domain/month";
import { monthText } from "../present";
import { applyStandardSchedule } from "../api/standard-week";

/**
 * The month's first run, when no one shown has a schedule. The standard week is given to every legal entity, so it is
 * offered in one press only to a tenant-wide schedule editor, and only while no one in scope has a schedule and no layer
 * applies by the month's last day; anyone else, and a partly scheduled tenant, is sent to the schedule tab instead.
 */
export function FirstSchedule({ month, onDone }: { month: string; onDone: (message: string) => void }) {
  const access = useQuery(myAccessQuery).data;
  const tenantWide = Boolean(access && accessRefusal(access, { domain: "attendance", level: "edit", tenant: true }) === null);
  const tr = useQuery(treeQuery(monthDates(month).at(-1))).data;
  const entities = tenantWide && tr && tr.people_total > 0 && tr.people_unscheduled === tr.people_total && !tr.nodes.some(n => n.layer)
    ? tr.nodes.filter(n => n.kind === "LEGAL_ENTITY").map(n => n.id)
    : [];
  const cmd = useCommand({
    // Read patterns afresh so a press after a partly failed one reuses the pattern it already added.
    run: async (_: undefined, key: string) =>
      applyStandardSchedule({ patterns: (await listPatterns()).items, entities, month, key }),
    invalidates: ["/api/v1/attendance"],
    onSuccess: () => onDone(t("attendance.firstRun.standard.done", { month: monthText(month) })),
  });
  return (
    <>
      <Banner
        tone="warn"
        title={t("attendance.firstRun.month.title")}
        actions={<>
          {entities.length > 0 && (
            <Button size="sm" variant="primary" disabled={cmd.isPending} onClick={() => cmd.mutate(undefined)}>
              {commitLabel({ kind: "attendanceStandardWeek", mode: "apply" })}
            </Button>
          )}
          <Link to="/attendance" search={{ tab: "schedule" }}>{t("attendanceRecords.empty.toSchedule")}</Link>
        </>}
      >
        {t(entities.length > 0 ? "attendance.firstRun.month.standard" : "attendance.firstRun.month.reason")}
      </Banner>
      {/* Several writes: a busy one may follow others that were saved, so the general "this was not saved" would be wrong. */}
      <CommandError error={cmd.error} own={code => REFUSED_BEFORE_WRITE.has(code) ? t("attendance.firstRun.standard.busy") : undefined} />
    </>
  );
}
