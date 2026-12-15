// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import { isMessageId, t } from "@console/i18n";
import { FORMATS, complete } from "../../../lib/pure/formats";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Composer } from "../../../ui/composer/composer";
import { MaskedField } from "../../../ui/masked-field/masked-field";
import { recordRrn } from "../api/record";

/**
 * Replaces the number on record during setup (the same passkey as recording it), asking nothing else. The replaced number
 * stays in history as its mask only. After go-live the server offers no correction here (can_correct is false).
 */
export function RrnCorrectSheet({ employeeId, who, onClose }: { employeeId: string; who: string; onClose: () => void }) {
  const input = useRef("");
  const [value, setValue] = useState("");
  const close = () => { input.current = ""; setValue(""); onClose(); };
  const command = useCommand({
    run: async () => {
      // The command captures the cleared ref, keeping digits out of mutation variables and callbacks.
      let secret = input.current;
      input.current = ""; setValue("");
      try { return await recordRrn(employeeId, secret, undefined, {}); }
      finally { secret = ""; }
    },
    forget: true,
    invalidates: ["/api/v1/employees/{id}/rrn", "/api/v1/employees"],
    settle: true,
    announce: () => t("empCard.rrn.corrected", { who }),
    onSuccess: onClose,
  });
  const ready = complete(FORMATS.rrn, value);
  return (
    <Composer
      open
      title={t("empCard.rrn.correctTitle")}
      subtitle={who}
      onClose={close}
      pending={command.isSending}
      locked={command.isChecking}
      error={command.error}
      notice={<CommandError error={command.error} recover={false} own={(code) => {
        const key = `empCard.rrn.error.${code}`;
        return isMessageId(key) ? t(key) : undefined;
      }} />}
      consequence={t("empCard.rrn.correctConsequence", { who })}
      action={{ kind: "profile", mode: "correct", count: 1 }}
      incomplete={!ready}
      onSubmit={() => { if (ready) command.mutate(undefined); }}
    >
      <MaskedField label={t("empCard.f.rrn")} required format={FORMATS.rrn} value={value} onChange={(next) => { input.current = next; setValue(next); command.reset(); }} />
    </Composer>
  );
}
