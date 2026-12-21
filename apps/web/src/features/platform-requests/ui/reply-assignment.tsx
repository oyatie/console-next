// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { assignReply, verifyAssignment, waiting, type Assignment, type WaitingItem } from "../api";
import s from "./requests.module.css";

export function ReplyAssignment({ row, after, refreshing }: {
  row: WaitingItem;
  after?: string;
  refreshing: boolean;
}) {
  const command = useCommand({
    run: assignReply,
    verify: (body: Assignment) => verifyAssignment(body, after),
    invalidates: [waiting],
    settle: true,
    forget: true,
    announce: (_, body) => t(body.claim ? "cases.handling" : "cases.available"),
  });
  const { position, assignment_version, assignment, org_id, request_id } = row;
  // Earlier servers list receipts without assignment capabilities.
  if (!position || assignment_version === undefined || !assignment) return null;
  const available = assignment === "AVAILABLE";
  const mine = assignment === "MINE";
  return (
    <div>
      <div className={s.tools}>
        <span className="t-sm">{t(mine ? "cases.handling" : available ? "cases.available" : "cases.taken")}</span>
        {(available || mine) && (
          <Button size="sm" variant="secondary" pending={command.isSending} disabled={command.isPending || refreshing}
            onClick={() => command.mutate({ org_id, request_id, position, expected_version: assignment_version, claim: available })}>
            {t(mine ? "cases.release" : "cases.claim")}
          </Button>
        )}
      </div>
      <CommandError error={command.error} />
    </div>
  );
}
