// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { COMMAND_NOT_APPLIED, useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { assignReply, waiting, type WaitingItem } from "../api";

const states = { AVAILABLE: "cases.available", MINE: "cases.handling", TAKEN: "cases.another" } as const;

export function ReplyAssignment({ row, refreshing }: {
  row: WaitingItem;
  refreshing: boolean;
}) {
  const command = useCommand({
    run: assignReply,
    // Repeating the same change is safe: the server answers it with the recorded result.
    verify: async () => COMMAND_NOT_APPLIED,
    invalidates: [waiting],
    settle: true,
    forget: true,
    announce: (_, body) => t(body.claim ? "cases.handling" : "cases.available"),
  });
  const { position, assignment_version, assignment, org_id, request_id } = row;
  // Earlier servers list receipts without assignment capabilities; later ones may send a state this build does not know.
  if (!position || assignment_version === undefined || !assignment || !Object.hasOwn(states, assignment)) return null;
  const available = assignment === "AVAILABLE";
  const mine = assignment === "MINE";
  return (
    <div>
      <div className="row">
        <span className="t-sm">{t(states[assignment as keyof typeof states])}</span>
        {(available || mine) && (
          <Button size="sm" variant="secondary" pending={command.isPending} disabled={refreshing && !command.isPending}
            onClick={() => command.mutate({ org_id, request_id, position, expected_version: assignment_version, claim: available })}>
            {t(mine ? "cases.release" : "cases.claim")}
          </Button>
        )}
      </div>
      <CommandError error={command.error} />
    </div>
  );
}
