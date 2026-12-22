// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { maskedAccount } from "../../../reference/person/present";
import { announce } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import type { ReadState } from "../../../lib/react/query-view";
import { Banner } from "../../../ui/banner/banner";
import { Button, Check } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Field, TextInput } from "../../../ui/field/field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Composer } from "../../../ui/composer/composer";
import { ApiError, myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { bankAccountQuery, confirmBankAccount, confirmBankAccountAlone, recordBankAccount, type BankSoleHolderOffer } from "../api/record";
import { FieldValue } from "./field-value";


/** Whether the reader holds Bank view anywhere: without it the account is never asked for. The whole number opens
 * only for a holder of Bank export, the grant the transfer file needs; the server decides at the person. */
export function useBankReadable() {
  const access = useQuery(myAccessQuery);
  const holds = (need: Parameters<typeof accessRefusal>[1]) => !!access.data && accessRefusal(access.data, need) !== "access_denied";
  return { access, readable: holds(operationAccess["GET /api/v1/employees/{id}/bank-account"]), revealable: holds({ domain: "bank", level: "export" }) };
}

/** The salary account on the person record: masked, revealed through the governed reveal, entered by a Bank edit holder. */
export function BankAccountField({ employeeId, who }: { employeeId: string; who: string }) {
  const { readable, revealable } = useBankReadable();
  const q = useQuery({ ...bankAccountQuery(employeeId), enabled: readable, retry: false });
  return <BankAccountRow employeeId={employeeId} who={who} q={q} readable={readable} revealable={revealable} />;
}

export function BankAccountRow({ employeeId, who, q, readable = true, revealable = false }: { employeeId: string; who: string; q: ReadState<components["schemas"]["EmployeeBankAccountStatus"]>; readable?: boolean; revealable?: boolean }) {
  const field = t("identifiers.bank.field");
  // Outside the reader's Bank grant the row is closed like any restricted field: there is nothing to retry.
  const closed = !readable || (q.error instanceof ApiError && q.error.status === 403);
  return <KeyValue items={[{
    key: "bank_account",
    label: field,
    value: closed ? t("people.field.restricted") : <QueryState q={q} inline>
      {(status) => status.account ? <>
        <FieldValue employeeId={employeeId} allowed={revealable} fieldCode="BANK_ACCOUNT" masked={maskedAccount(status.account.bank_name, status.account.account_last4)} field={field} who={who} />
        {!status.account.confirmed_at && <> <Chip tone="warn">{t("identifiers.bank.unconfirmed")}</Chip></>}
      </> : t("identifiers.bank.none")}
    </QueryState>,
    action: q.data?.can_edit ? <>
      {q.data.can_confirm && q.data.account && <SecondConfirmEntry employeeId={employeeId} who={who} account={q.data.account} />}
      {q.data.sole_holder && q.data.account && <SoleConfirmEntry employeeId={employeeId} who={who} account={q.data.account} offer={q.data.sole_holder} />}
      <BankAccountEntry employeeId={employeeId} who={who} seen={q.data.account?.recorded_at ?? null} />
    </> : undefined,
  }]} />;
}

/** The second Bank holder's confirmation of the account HR entered, for an employee with no account of their own. */
function SecondConfirmEntry({ employeeId, who, account }: { employeeId: string; who: string; account: components["schemas"]["MaskedBankAccount"] }) {
  const [open, setOpen] = useState(false);
  const confirm = useCommand({
    run: () => confirmBankAccount(employeeId, account.recorded_at),
    invalidates: ["/api/v1/employees/{id}/bank-account"],
    onSuccess: () => setOpen(false),
    announce: () => t("identifiers.bank.secondConfirmed"),
  });
  return <>
    <Button variant="ghost" onClick={() => setOpen(true)}>{t("identifiers.bank.secondConfirm")}</Button>
    {open && <Composer
      open
      title={t("identifiers.bank.secondConfirm")}
      onClose={() => setOpen(false)}
      pending={confirm.isSending}
      locked={confirm.isChecking}
      error={confirm.error}
      notice={<CommandError error={confirm.error} recover={false} own={bankError} />}
      consequence={t("identifiers.bank.secondConsequence", { who })}
      action={{ kind: "profile", mode: "confirm", count: 1 }}
      onSubmit={() => confirm.mutate(undefined)}
    >
      <div className="num">{[maskedAccount(account.bank_name, account.account_last4), account.holder_name].join(" · ")}</div>
    </Composer>}
  </>;
}

/**
 * The only Bank holder's confirmation of an account they entered, offered by the server on a recorded exception: an
 * acknowledgement and a passkey bound to the offer. The browser never infers that nobody else could confirm.
 */
function SoleConfirmEntry({ employeeId, who, account, offer }: { employeeId: string; who: string; account: components["schemas"]["MaskedBankAccount"]; offer: BankSoleHolderOffer }) {
  const [open, setOpen] = useState(false);
  // The acknowledgement holds for the offer it was given on: an offer refreshed after a refusal asks again.
  const [acknowledgedFor, setAcknowledgedFor] = useState<string>();
  const acknowledged = acknowledgedFor === offer.payload_hash;
  const confirm = useCommand({
    run: () => confirmBankAccountAlone(employeeId, account.recorded_at, offer),
    invalidates: ["/api/v1/employees/{id}/bank-account"],
    settle: true,
    onSuccess: () => setOpen(false),
    announce: () => t("identifiers.bank.soleConfirmed"),
  });
  const cancelled = confirm.error instanceof Error && confirm.error.message === "passkey_cancelled";
  const at = fmtDate(offer.review_due_at);
  const review = offer.self_receipt ? t("identifiers.bank.soleReviewSelf", { at }) : t("identifiers.bank.soleReview", { count: offer.notice_count, at });
  const acknowledge = offer.self_receipt ? t("identifiers.bank.soleAcknowledgeSelf") : t("identifiers.bank.soleAcknowledge", { count: offer.notice_count });
  const own = (code: string) => code === "lifecycle.refuse.stale_version" ? t("identifiers.bank.soleChanged") : bankError(code);
  return <>
    <Button variant="ghost" onClick={() => { setAcknowledgedFor(undefined); setOpen(true); }}>{t("identifiers.bank.soleConfirm")}</Button>
    {open && <Composer
      open
      title={t("identifiers.bank.soleConfirm")}
      onClose={() => setOpen(false)}
      pending={confirm.isSending}
      locked={confirm.isChecking}
      error={confirm.error}
      notice={cancelled ? <Banner tone="info" live="polite">{t("identifiers.bank.soleCancelled")}</Banner> : <CommandError error={confirm.error} recover={false} own={own} />}
      consequence={<>{t("identifiers.bank.soleRule", { who })} {review}</>}
      action={{ kind: "profile", mode: "confirm", count: 1 }}
      incomplete={!acknowledged}
      onSubmit={() => { if (acknowledged) confirm.mutate(undefined); }}
    >
      <div className="num">{[maskedAccount(account.bank_name, account.account_last4), account.holder_name].join(" · ")}</div>
      <Check checked={acknowledged} onChange={on => setAcknowledgedFor(on ? offer.payload_hash : undefined)}>{acknowledge}</Check>
    </Composer>}
  </>;
}

function BankAccountEntry({ employeeId, who, seen }: { employeeId: string; who: string; seen: string | null }) {
  const [open, setOpen] = useState(false);
  return <>
    <Button variant="ghost" onClick={() => setOpen(true)}>{t(seen ? "identifiers.bank.change" : "identifiers.bank.record")}</Button>
    {open && <BankAccountSheet employeeId={employeeId} who={who} seen={seen} onClose={() => setOpen(false)} />}
  </>;
}

const blank = { bank_name: "", bank_code: "", account_number: "", holder_name: "" };

const bankError = (code: string) => {
  const key = `identifiers.bank.error.${code}`;
  return isMessageId(key) ? t(key) : undefined;
};

/** Enters or replaces the account, naming the version seen. The number lives in a ref until sent, never in the command's variables. */
function BankAccountSheet({ employeeId, who, seen, onClose }: { employeeId: string; who: string; seen: string | null; onClose: () => void }) {
  const number = useRef("");
  const [form, setForm] = useState(blank);
  const command = useCommand({
    // The number stays until the write settles: a refusal leaves it to correct, and a replay of a
    // lost answer sends the same number.
    run: () => recordBankAccount(employeeId, { ...form, account_number: number.current, expected_recorded_at: seen }),
    forget: true,
    invalidates: ["/api/v1/employees/{id}/bank-account"],
    onSuccess: () => { number.current = ""; setForm(blank); announce(t("identifiers.bank.recorded", { who })); onClose(); },
  });
  const set = (key: keyof typeof blank) => (e: { target: { value: string } }) => {
    if (key === "account_number") number.current = e.target.value;
    setForm((f) => ({ ...f, [key]: e.target.value }));
    command.reset();
  };
  const close = () => { number.current = ""; setForm(blank); onClose(); };
  const ready = form.bank_name.trim() && /^\d{3}$/.test(form.bank_code.trim()) && form.account_number.trim() && form.holder_name.trim();
  return (
    <Composer
      open
      title={t("identifiers.bank.title")}
      onClose={close}
      pending={command.isSending}
      locked={command.isChecking}
      error={command.error}
      notice={<CommandError error={command.error} recover={false} own={bankError} />}
      consequence={t("identifiers.bank.consequence", { who })}
      action={{ kind: "profile", mode: "save", count: 1 }}
      incomplete={!ready}
      onSubmit={() => { if (ready) command.mutate(undefined); }}
    >
      <Field label={t("identifiers.bank.bankName")} required>{(p) => <TextInput {...p} maxLength={40} value={form.bank_name} onChange={set("bank_name")} />}</Field>
      <Field label={t("identifiers.bank.bankCode")} required>{(p) => <TextInput {...p} inputMode="numeric" maxLength={3} value={form.bank_code} onChange={set("bank_code")} />}</Field>
      <Field label={t("identifiers.bank.number")} required>{(p) => <TextInput {...p} inputMode="numeric" autoComplete="off" maxLength={24} value={form.account_number} onChange={set("account_number")} />}</Field>
      <Field label={t("identifiers.bank.holder")} required>{(p) => <TextInput {...p} maxLength={100} value={form.holder_name} onChange={set("holder_name")} />}</Field>
    </Composer>
  );
}
