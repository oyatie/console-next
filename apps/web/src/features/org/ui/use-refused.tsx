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
import { refusedText } from "../../../reference/org/domain/found";
import { Button } from "../../../ui/button/button";
import { commitLabel } from "../../../ui/composer/actions";
import { blockerCodes, changeCommands } from "../api";
import { dateStops, dayAfterRefusal, refusedNext, rescheduledNote } from "../present";
import type { Note } from "./use-note";

type Detail = components["schemas"]["OrgChangeDetail"];

export type RefusedProps = {
  d: Detail;
  refused: Parameters<typeof refusedText>[0];
  canMove: boolean;
  /** The change is being read again: the press waits for it. */
  busy?: boolean;
  refetch: () => Promise<{ data?: Detail }>;
  onMoved: (receipt: Note) => void;
};

/**
 * A due change that could not apply: what stopped it and, where another day is all it needs, the one press that moves it
 * there. Else what is left to do.
 */
export function useRefused({ d, refused, canMove, busy, refetch, onMoved, row }: RefusedProps & { row?: boolean }) {
  const to = dayAfterRefusal(refused, todayKst());
  const move = useCommand({
    run: () => landed(() => changeCommands(d.id).edit({ effectiveDate: to, expected_version: d.version }), refetch, (x) => x.effectiveDate === to && x.status === "APPROVED"),
    invalidates: ["/api/v1/me/action-inbox", ...ORG_READS],
    onSuccess: (saved) => onMoved(rescheduledNote(d, to!, saved === LANDED ? undefined : saved.preflight)),
  });
  return {
    title: t("orgChange.scheduled.refused", { date: fmtDate(d.effectiveDate) }),
    why: [refusedText(refused), refusedNext(refused, canMove)].filter(Boolean),
    press: to && canMove && (
      <Button variant={row ? undefined : "primary"} size={row ? "sm" : undefined} disabled={busy || move.isPending} onClick={() => move.mutate(undefined)}>
        {commitLabel({ kind: "orgChange", mode: "change", to: shortMonthDay(to)! })}
      </Button>
    ),
    failed: <CommandError error={move.error} own={(code) => ({
      preflight_blocked: dateStops(blockerCodes(move.error)),
      "lifecycle.refuse.stale_version": t("common.failed.code.stale_revision"),
    })[code]} />,
  };
}
