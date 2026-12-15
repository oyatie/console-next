import { verbLabel } from "../../../ui/composer/actions";
import { useState } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { ORG_READS } from "../../../reference/org/api";
import { Composer } from "../../../ui/composer/composer";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { changeCommands, me, movedElsewhere, probed } from "../api";
import { elsewhereNote, type Note } from "./use-note";

type Detail = components["schemas"]["OrgChangeDetail"];
/** The longest reason the change keeps. */
const REASON_MAX = 4000;

/**
 * Cancelling a draft or a scheduled change (schedule cancel, org-02), or withdrawing one in approval, with its reason: what
 * it does is said first, and the button waits for the reason. Cancelled, nothing of it applies and the reason stays on the
 * record; whoever withdraws another's change tells its drafter the reason.
 */
export function CancelDialog({ d, title, scheduled, open, onClose, refetch, onNote }: {
  d: Detail;
  title: string;
  scheduled: boolean;
  open: boolean;
  onClose: () => void;
  refetch: () => Promise<{ data?: Detail }>;
  onNote: (n: Note) => void;
}) {
  const [reason, setReason] = useState("");
  const withdraw = d.status === "IN_APPROVAL";
  const words = scheduled ? "orgChange.scheduled.cancel" : withdraw ? "orgChange.withdraw" : "orgChange.cancel";
  const consequence = scheduled ? "orgChange.scheduled.cancel.consequence"
    : !withdraw ? "orgChange.cancel.consequence"
    : d.draftedBy === me() ? "orgChange.withdraw.consequence" : "orgChange.withdraw.consequence.other";
  const cancel = useCommand({
    run: () => probed(() => changeCommands(d.id).cancel(reason.trim()), refetch, (x) => x.status === "CANCELLED", (x) => movedElsewhere(x, ["CANCELLED"])),
    invalidates: ORG_READS,
    onSuccess: (other) => {
      onClose();
      onNote(other ? elsewhereNote(other) : { message: t(scheduled ? "orgChange.receipt.unscheduled" : withdraw ? "orgChange.receipt.withdrawn" : "orgChange.receipt.cancelled", { title, code: d.code }) });
    },
  });
  return (
    <Composer open={open} title={t(words)}
      onClose={onClose} pending={cancel.isPending} tone="danger"
      action={{ kind: "orgChange", mode: withdraw ? "withdraw" : "cancel" }}
      consequence={t(consequence, { title })}
      error={cancel.error} notice={<CommandError error={cancel.error} />}
      blocked={!reason.trim() ? { reason: t(withdraw ? "orgChange.withdraw.needReason" : "orgChange.cancel.needReason") } : undefined}
      onSubmit={() => { if (reason.trim()) cancel.mutate(undefined); }}
    >
      <Field label={t("composer.reason", { verb: verbLabel(withdraw ? "withdraw" : "cancel") })} required
        hint={t("uiReason.count", { count: reason.length, max: REASON_MAX })}>
        {(p) => <TextArea {...p} maxLength={REASON_MAX} value={reason} onChange={(e) => setReason(e.target.value)} />}
      </Field>
    </Composer>
  );
}
