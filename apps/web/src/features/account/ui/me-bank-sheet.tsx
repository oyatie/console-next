// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Ahead } from "../../../lib/react/part";
import { useOpenedAt } from "../../../lib/react/use-opened";
import { isBank, type Bank } from "../../../reference/bank/domain/find";
import { BankField, bankSearch } from "../../../reference/bank/ui/bank-field";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { confirmMyBankAccount, reportMyBankAccount, selfEditError, updateMyBankAccount } from "../api";
import { SelfChangeRequestSheet } from "./me-edit-sheet";
import s from "./account.module.css";

/** Confirms the salary account HR recorded, as it stands, with a passkey. */
export function BankAccountConfirmButton({ employeeId, seen }: { employeeId: string; seen: string }) {
  const confirm = useCommand({
    run: () => confirmMyBankAccount(employeeId, seen),
    invalidates: ["/api/v1/me/profile"],
    announce: () => t("account.selfEdit.bankConfirmed"),
  });
  return <>
    <Button size="sm" variant="primary" className={s.actionBtn} disabled={confirm.isPending} onClick={() => confirm.mutate(undefined)}>
      {t("account.selfEdit.bankConfirm")}
    </Button>
    <CommandError error={confirm.error} own={selfEditError} />
  </>;
}

/** Reports a change the employee did not make: payroll holds the pay until the account is confirmed or corrected. */
export function BankAccountReportButton({ employeeId, seen }: { employeeId: string; seen: string }) {
  const report = useCommand({
    run: () => reportMyBankAccount(employeeId, seen),
    invalidates: ["/api/v1/me/profile"],
    announce: () => t("account.selfEdit.bankReported"),
  });
  return <>
    <Button size="sm" variant="secondary" className={s.actionBtn} disabled={report.isPending} onClick={() => report.mutate(undefined)}>
      {t("account.selfEdit.bankReport")}
    </Button>
    <CommandError error={report.error} own={selfEditError} />
  </>;
}

/**
 * Enters the employee's own salary account, or corrects the one seen, whose bank and holder stand until changed: applied at
 * once and confirmed by its holder. The number lives in a ref until sent, never in the command's variables.
 */
export function BankAccountChangeButton({ employeeId, account }: { employeeId: string; account: components["schemas"]["SelfBankAccount"] | null }) {
  const seen = account?.recorded_at ?? null;
  const opened = useOpenedAt(seen, seen);
  const [open, setOpen] = useState(false);
  const number = useRef("");
  const [typed, setTyped] = useState("");
  const [bank, setBank] = useState<Bank | null>(null);
  const [holder, setHolder] = useState("");
  const start = () => {
    opened.reopen();
    number.current = "";
    setTyped("");
    setBank(account && !account.doubt ? account : null);
    setHolder(account?.holder_name ?? "");
    save.reset();
  };
  const save = useCommand({
    // The number stays until the write settles: a refusal leaves it to correct, and a replay of a
    // lost answer sends the same number.
    run: () => updateMyBankAccount(employeeId, { bank_code: bank!.bank_code, bank_name: bank!.bank_name, holder_name: holder, account_number: number.current }, opened.at),
    forget: true,
    invalidates: ["/api/v1/me/profile"],
    onSuccess: () => { number.current = ""; setOpen(false); },
    announce: () => t("account.selfEdit.bankSaved"),
  });
  const close = () => {
    if (save.isSending) return;
    number.current = "";
    setOpen(false);
    save.reset();
  };
  const ready = isBank(bank) && typed.trim() && holder.trim();
  return <>
    <Ahead of={bankSearch} />
    <SelfChangeRequestSheet
      open={open}
      title={t("account.selfEdit.bankEditTitle")}
      submitLabel={t("account.selfEdit.bankSave")}
      isSending={save.isSending}
      isPending={save.isPending}
      error={save.error}
      submitDisabled={!ready}
      onOpen={() => { start(); setOpen(true); }}
      onClose={close}
      onSubmit={() => { if (!save.isPending) save.mutate(undefined, { onError: opened.refused }); }}
    >
      <BankField label={t("account.selfEdit.bankName")} required value={bank} stored={account?.bank_code} onChange={(next) => { setBank(next); save.reset(); }} />
      <Field label={t("account.selfEdit.bankNumber")} required>{(p) => <TextInput {...p} inputMode="numeric" autoComplete="off" maxLength={24} value={typed} onChange={(e) => { number.current = e.target.value; setTyped(e.target.value); save.reset(); }} />}</Field>
      <Field label={t("account.selfEdit.bankHolder")} required>{(p) => <TextInput {...p} maxLength={100} value={holder} onChange={(e) => { setHolder(e.target.value); save.reset(); }} />}</Field>
    </SelfChangeRequestSheet>
  </>;
}
