// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { shortMonthDay } from "../../../lib/pure/kst-day";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { landed, LANDED } from "../../../lib/react/landed";
import { ORG_READS } from "../../../reference/org/api";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { commitLabel } from "../../../ui/composer/actions";
import { blockerCodes, changeCommands } from "../api";
import { dateStops, dayAfterRefusal, refusedText, rescheduledText } from "../present";

type Detail = components["schemas"]["OrgChangeDetail"];

/**
 * A due change that could not apply: what stopped it and, where another day is all it needs, the one press that moves it
 * there. Anything else it waits for, and the schedule applies it once that is resolved. `row`: inside an inbox row.
 */
export function ChangeRefused({ d, refused, canMove, row, busy, refetch, onMoved }: {
  d: Detail;
  refused: Parameters<typeof refusedText>[0];
  canMove: boolean;
  row?: boolean;
  /** The change is being read again: the press waits for it. */
  busy?: boolean;
  refetch: () => Promise<{ data?: Detail }>;
  onMoved: (receipt: string) => void;
}) {
  const to = dayAfterRefusal(refused, todayKst());
  const move = useCommand({
    run: () => landed(() => changeCommands(d.id).edit({ effectiveDate: to, expected_version: d.version }), refetch, (x) => x.effectiveDate === to),
    invalidates: ["/api/v1/me/action-inbox", ...ORG_READS],
    onSuccess: (saved) => onMoved(rescheduledText(d, to!, saved === LANDED ? undefined : saved.preflight)),
  });
  const press = to && canMove && (
    <Button variant={row ? undefined : "primary"} size={row ? "sm" : undefined} disabled={busy || move.isPending} onClick={() => move.mutate(undefined)}>
      {commitLabel({ kind: "orgChange", mode: "change", to: shortMonthDay(to)! })}
    </Button>
  );
  const failed = <CommandError error={move.error} own={(code) => ({
    preflight_blocked: dateStops(blockerCodes(move.error)),
    "lifecycle.refuse.stale_version": t("common.failed.code.stale_revision"),
  })[code]} />;
  if (row) return <div className="form"><span className="muted">{refusedText(refused)}</span>{press && <div className="row">{press}</div>}{failed}</div>;
  return (
    <>
      <Banner tone="danger" title={t("orgChange.scheduled.refused", { date: fmtDate(d.effectiveDate) })} actions={press}>
        <p>{refusedText(refused)}</p>
        {!to && <p>{t("orgChange.scheduled.refused.waits")}</p>}
      </Banner>
      {failed}
    </>
  );
}
