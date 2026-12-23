// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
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

const blank = { bank_name: "", bank_code: "", account_number: "", holder_name: "" };

/**
 * Enters or corrects the employee's own salary account: applied at once and confirmed by its holder. The number lives
 * in a ref until sent, never in the command's variables.
 */
export function BankAccountChangeButton({ employeeId, seen }: { employeeId: string; seen: string | null }) {
  const [open, setOpen] = useState(false);
  const number = useRef("");
  const [form, setForm] = useState(blank);
  const save = useCommand({
    // The number stays until the write settles: a refusal leaves it to correct, and a replay of a
    // lost answer sends the same number.
    run: () => updateMyBankAccount(employeeId, { ...form, account_number: number.current }, seen),
    forget: true,
    invalidates: ["/api/v1/me/profile"],
    onSuccess: () => { number.current = ""; setForm(blank); setOpen(false); },
    announce: () => t("account.selfEdit.bankSaved"),
  });
  const set = (key: keyof typeof blank) => (e: { target: { value: string } }) => {
    if (key === "account_number") number.current = e.target.value;
    setForm((f) => ({ ...f, [key]: e.target.value }));
    save.reset();
  };
  const close = () => {
    if (save.isSending) return;
    number.current = "";
    setForm(blank);
    setOpen(false);
    save.reset();
  };
  const ready = form.bank_name.trim() && /^\d{3}$/.test(form.bank_code.trim()) && form.account_number.trim() && form.holder_name.trim();
  return (
    <SelfChangeRequestSheet
      open={open}
      title={t("account.selfEdit.bankEditTitle")}
      submitLabel={t("account.selfEdit.bankSave")}
      isSending={save.isSending}
      isPending={save.isPending}
      error={save.error}
      submitDisabled={!ready}
      onOpen={() => { save.reset(); setOpen(true); }}
      onClose={close}
      onSubmit={() => { if (!save.isPending) save.mutate(undefined); }}
    >
      <Field label={t("account.selfEdit.bankName")} required>{(p) => <TextInput {...p} maxLength={40} value={form.bank_name} onChange={set("bank_name")} />}</Field>
      <Field label={t("account.selfEdit.bankCode")} required>{(p) => <TextInput {...p} inputMode="numeric" maxLength={3} value={form.bank_code} onChange={set("bank_code")} />}</Field>
      <Field label={t("account.selfEdit.bankNumber")} required>{(p) => <TextInput {...p} inputMode="numeric" autoComplete="off" maxLength={24} value={form.account_number} onChange={set("account_number")} />}</Field>
      <Field label={t("account.selfEdit.bankHolder")} required>{(p) => <TextInput {...p} maxLength={100} value={form.holder_name} onChange={set("holder_name")} />}</Field>
    </SelfChangeRequestSheet>
  );
}
