// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { Undo2, UserPlus, X } from "lucide-react";
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Banner } from "../../../ui/banner/banner";
import { Button, IconButton } from "../../../ui/button/button";
import { employeeWarningText } from "../present";
import { useUndoRegister } from "./use-register";
import { receipts, useReceipts } from "./use-register-receipts";

/**
 * The last registration as one line over the form: who, the employee number the server gave, what it warned of, and what
 * comes next (their record, an account); in setup it can be undone. Earlier ones whose registration number was not
 * recorded stay counted under it until dismissed, as on the roster.
 */
export function RegisterLast({ onInvite }: { onInvite?: (id: string) => void }) {
  const undo = useUndoRegister();
  const [r, ...earlier] = useReceipts();
  if (!r) return null;
  const missed = earlier.filter((x) => x.missedNumber).length;
  const notes = [...(r.warnings ?? []).map(employeeWarningText), ...(r.missedNumber ? [r.missedNumber] : [])];
  return (
    <>
      {/* One strip stays mounted for the newest, so its live region announces each registration as it changes. */}
      <Banner
        key="newest" tone={notes.length ? "warn" : "ok"} placement="page" live="polite"
        title={[t("register.saved", { name: r.name, number: r.number }), r.at].filter(Boolean).join(" · ")}
        actions={<>
          <Link to="/people/$id" params={{ id: r.id }} search={{}} className="link">{t("register.openRecord")}</Link>
          {onInvite && <Button size="sm" onClick={() => onInvite(r.id)}><UserPlus size={14} aria-hidden />{t("people.account.invite")}</Button>}
          {r.undoable && <Button size="sm" disabled={undo.isPending} onClick={() => undo.mutate({ id: r.id, updatedAt: r.updatedAt }, { onSuccess: () => receipts.drop(r.id) })}><Undo2 size={14} aria-hidden />{t("uiReceipt.undoApplied")}</Button>}
          <IconButton size="sm" variant="ghost" label={t("uiReceipt.dismiss")} onClick={() => receipts.drop(r.id)}><X size={14} aria-hidden /></IconButton>
        </>}
      >
        {notes.length > 0 && notes.join(" · ")}
      </Banner>
      {missed > 0 && (
        <Banner
          tone="warn" placement="page" live="polite" title={t("register.rrn.missedEarlier", { n: missed })}
          actions={<>
            <Link to="/people/data-health" className="link">{t("dataHealth.title")}</Link>
            <IconButton size="sm" variant="ghost" label={t("uiReceipt.dismiss")} onClick={receipts.dropMissed}><X size={14} aria-hidden /></IconButton>
          </>}
        />
      )}
      <CommandError error={undo.error} />
    </>
  );
}
