// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { APPROVAL_ROLE, label } from "../../../lib/labels";
import { freshOnOpen } from "../../../lib/query";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { ORG_READS } from "../../../reference/org/api";
import { refusedText } from "../../../reference/org/domain/found";
import { noteChange } from "../../../reference/org/ui/use-change-note";
import { Button } from "../../../ui/button/button";
import { TurnChip } from "../../../ui/chip";
import { Dialog } from "../../../ui/dialog";
import { commitLabel } from "../../../ui/composer/actions";
import { changeCommands, changeQuery } from "../api";
import { refusalMet, refusalNow } from "../present";
import { EffectuateConsequence } from "./effectuate-consequence";
import { noteApproved } from "./use-note";
import { InboxRefused } from "./inbox-refused";
import { mustOpen, useShownChange } from "./use-shown-change";

/** The inbox keeps its inline verbs; the record supplies the current step and application consequence. */
export function InboxCommand({
  id,
  command,
  canDecide = true,
  focusAfter = "inbox-title",
}: {
  id: string;
  command: "approve" | "effectuate";
  canDecide?: boolean;
  focusAfter?: string;
}) {
  const detail = freshOnOpen(useQuery({ ...changeQuery(id), refetchOnMount: "always" }));
  const step = detail.data?.approvalSteps.find((s) => s.decision === "PENDING");
  const role = step ? label(APPROVAL_ROLE, step.roleKey) : "";
  const shown = useShownChange(command === "approve" ? detail.data : undefined);
  const [open, setOpen] = useState(false);
  const action = useCommand({
    run: () => command === "approve" ? changeCommands(id).decide(step!.id, "APPROVED", shown.version) : changeCommands(id).effectuate(),
    // The receipt lands with the row's next state, never beside the old one.
    awaitFirstRead: true,
    invalidates: ["/api/v1/me/action-inbox", ...ORG_READS, ...(command === "effectuate" ? ["/api/v1/employees", "/api/v1/employment-assignments"] as const : [])],
    onSuccess: (now) => {
      setOpen(false);
      if (command === "approve") noteApproved(detail.data!, now);
      focusSoon(focusAfter);
    },
    announce: command === "approve" ? () => t("org.change.decided.APPROVED", { role }) : undefined,
  });
  if (command === "approve" && canDecide === false) return null;
  const disabled = !detail.isSuccess || detail.isPending || detail.isFetching || shown.reading || action.isPending;
  if (command === "approve") return <div className="row">
    {step && <TurnChip>{t("orgChange.turn", { role })}</TurnChip>}
    <Button size="sm" disabled={disabled || !step || mustOpen(shown, action.error)} onClick={() => action.mutate(undefined)}>{commitLabel({ kind: "orgChange", mode: "approve" })}</Button>
    <CommandError error={action.error ?? shown.unread} read={!action.error} />
  </div>;
  const met = refusalMet(action.error);
  const refused = detail.data && (met ?? refusalNow(detail.data));
  if (refused) return <>
    {met && <CommandError error={action.error} own={() => refusedText(met)} />}
    <InboxRefused d={detail.data!} refused={refused} canMove busy={disabled} refetch={detail.refetch} onMoved={(moved) => {
      noteChange({ id, code: detail.data!.code, on: "inbox", ...moved });
      focusSoon(focusAfter);
    }} />
  </>;
  return <div className="form">
    <QueryState q={detail}>{(d) => <EffectuateConsequence d={d} />}</QueryState>
    <Button size="sm" disabled={disabled} onClick={() => setOpen(true)}>{t("org.change.effectuate")}</Button>
    <Dialog open={open} title={t("org.change.effectuate")} onClose={() => setOpen(false)}>
      <QueryState q={detail}>{(d) => <EffectuateConsequence d={d} />}</QueryState>
      <CommandError error={action.error} />
      <div className="form__actions">
        <Button onClick={() => setOpen(false)}>{t("composer.dismiss")}</Button>
        <Button variant="primary" disabled={disabled} onClick={() => action.mutate(undefined)}>{commitLabel({ kind: "orgChange", mode: "apply" })}</Button>
      </div>
    </Dialog>
  </div>;
}
