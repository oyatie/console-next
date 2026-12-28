// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { KeyRound } from "lucide-react";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { personName } from "../../../reference/person/present";
import { Button } from "../../../ui/button/button";
import { SelectField } from "../../../ui/select/select-field";
import { designateOpsHolder } from "../api";

type Candidate = NonNullable<components["schemas"]["OpsAccount"]["candidates"]>[number];

// oxlint-disable-next-line react/only-export-components -- The card's other commands share the refusals' words.
export const ownCode = (code: string | undefined) => {
  const key = code ? `account.opsSecurity.code.${code}` : "";
  return key && isMessageId(key) ? t(key) : undefined;
};

/** Names the second holder of the ops account, or in a handover the next one, who may hold roles: whom, what it gives them, one passkey. */
export function OpsDesignate({ candidates, handover = false, onDone, onBack }: { candidates: Candidate[]; handover?: boolean; onDone: (name: string) => void; onBack?: () => void }) {
  const pick = t(handover ? "account.opsSecurity.handoverPick" : "account.opsSecurity.designatePick");
  const [id, setId] = useState<string | null>(null);
  const chosen = candidates.find((c) => c.account_id === id);
  const designate = useCommand({
    run: () => designateOpsHolder(id!),
    invalidates: ["/api/v1/access/ops", "/api/v1/auth/recovery/status", "/api/v1/directory", "/api/v1/users", "/api/v1/me/action-inbox"],
    onSuccess: () => onDone(personName(chosen?.display_name)),
  });
  return (
    <div className="form">
      {candidates.length === 0 ? (
        <p className="muted">{t(handover ? "account.opsSecurity.handoverNone" : "account.opsSecurity.designateNone")}</p>
      ) : (
        <SelectField
          label={pick}
          placeholder={pick}
          options={candidates.map((c) => ({
            id: c.account_id,
            label: c.sign_in_id ? `${personName(c.display_name)} (${c.sign_in_id})` : personName(c.display_name),
          }))}
          value={id}
          onChange={(v) => setId(v || null)}
        />
      )}
      {chosen && (
        <p className="muted">{t("account.opsSecurity.designateConsequence", { name: personName(chosen.display_name) })}</p>
      )}
      <PasskeyError error={designate.error} own={ownCode} />
      <div className="form__actions">
        {onBack && <Button onClick={onBack} disabled={designate.isPending}>{t("common.back")}</Button>}
        {candidates.length > 0 && <Button variant="primary" disabled={designate.isPending || !id} onClick={() => designate.mutate(undefined)}>
          <KeyRound size={16} aria-hidden /> {t("account.opsSecurity.designateCommit")}
        </Button>}
      </div>
    </div>
  );
}
