// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { isMessageId, t } from "@console/i18n";
import { FORMATS, complete } from "../../../lib/pure/formats";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { checklistRef } from "../../../reference/entity/api";
import { ChipChoice } from "../../../ui/choice/chip-choice";
import { Composer } from "../../../ui/composer/composer";
import { MaskedField } from "../../../ui/masked-field/masked-field";
import { recordRrn } from "../api/record";
import { FIX_REASONS } from "../domain/fix";

/**
 * Replaces the number on record (the same passkey as recording it). The replaced number stays in history as its mask
 * only. In setup nothing else is asked; after go-live the correction says why, as every other correction does.
 */
export function RrnCorrectSheet({ employeeId, who, onClose }: { employeeId: string; who: string; onClose: () => void }) {
  const input = useRef("");
  const [value, setValue] = useState("");
  const [why, setWhy] = useState<string | null>(null);
  const [tried, setTried] = useState(false);
  const asks = useQuery({ ...checklistRef, retry: false }).data?.phase !== "SETUP";
  const close = () => { input.current = ""; setValue(""); onClose(); };
  const command = useCommand({
    run: async () => {
      // The command captures the cleared ref, keeping digits out of mutation variables and callbacks.
      let secret = input.current;
      input.current = ""; setValue("");
      try { return await recordRrn(employeeId, secret, undefined, asks && why ? { reason_code: why } : {}); }
      finally { secret = ""; }
    },
    forget: true,
    invalidates: ["/api/v1/employees/{id}/rrn", "/api/v1/employees"],
    settle: true,
    announce: () => t("empCard.rrn.corrected", { who }),
    onSuccess: onClose,
  });
  const ready = complete(FORMATS.rrn, value) && !(asks && !why);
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
      onSubmit={() => (ready ? command.mutate(undefined) : setTried(true))}
    >
      <MaskedField label={t("empCard.f.rrn")} required format={FORMATS.rrn} value={value} onChange={(next) => { input.current = next; setValue(next); command.reset(); }} />
      {asks && <ChipChoice label={t("empFix.why")} options={FIX_REASONS.map((r) => ({ value: r, label: t(`empFix.reason.${r}`) }))} value={why} onChange={setWhy} required invalid={tried && !why} />}
    </Composer>
  );
}
