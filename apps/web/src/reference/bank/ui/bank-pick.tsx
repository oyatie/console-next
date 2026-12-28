// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { focusOnOpen, focusOnce } from "../../../lib/react/focus-once";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { PathPicker, type PathOption } from "../../../ui/path-picker/path-picker";
import { bankListQuery } from "../api";
import { bankFor, findBanks, type Bank } from "../domain/find";

const OTHER = "other";
const EXTRA = "extra:";
const openFirst = (el: HTMLElement | null) => {
  focusOnOpen(el);
  el?.querySelector("button")?.click();
};

/**
 * The bank of a salary account, chosen from the official list by any name it is known by; its code comes with it. A name that
 * several banks carry stays a question. A bank not on the list, or a list that cannot be read, is written by hand.
 */
export function BankPick({ label, required, value, onChange, extras = [], extra, onExtra, error, dense, stored, focus }: {
  label: string;
  required: boolean;
  value: Bank | null;
  /** By hand, a bank half written too: `isBank` tells whether it can be sent. */
  onChange: (bank: Bank | null) => void;
  /** Answers that are no bank, above the list, such as cash: the one chosen is `extra` and is handed to `onExtra`. */
  extras?: readonly { value: string; label: string }[];
  extra?: string | null;
  onExtra?: (value: string) => void;
  error?: string;
  /** In a table's cell: no label or message of its own. */
  dense?: boolean;
  /** The code of the account being corrected: that of a bank merged away offers the one to ask for. */
  stored?: string;
  /** The first field of the form it opens with; "open": with its list, pressed for before it was there. */
  focus?: boolean | "open";
}) {
  const { data, isPending } = useQuery({ ...bankListQuery, retry: false });
  const banks = data?.items ?? [];
  const [asked, setAsked] = useState(false);
  const [unknown, setUnknown] = useState(false);
  const first = focus === "open" ? openFirst : focus ? focusOnOpen : undefined;
  const listed = value === null ? banks.length > 0 : banks.some((bank) => bank.code === value.bank_code);

  if (asked || (!isPending && !listed && extra == null)) {
    const write = (part: Partial<Bank>) => onChange({ bank_code: "", bank_name: "", ...value, ...part });
    const names = { ref: asked ? focusOnce : first, maxLength: 40, value: value?.bank_name ?? "", onChange: (e: { target: { value: string } }) => write({ bank_name: e.target.value }) };
    const code = { className: "code", inputMode: "numeric" as const, maxLength: 3, value: value?.bank_code ?? "", onChange: (e: { target: { value: string } }) => write({ bank_code: e.target.value.trim() }) };
    const codeLabel = t("identifiers.bank.bankCode");
    return <>
      {dense ? <TextInput aria-label={label} {...names} /> : <Field label={label} required={required} error={error}>{(p) => <TextInput {...p} {...names} />}</Field>}
      {dense ? <TextInput aria-label={codeLabel} {...code} /> : <Field label={codeLabel} required={required}>{(p) => <TextInput {...p} {...code} />}</Field>}
      {banks.length > 0 && <div><Button variant="ghost" size="sm" onClick={() => { setAsked(false); onChange(null); }}>{t("identifiers.bank.fromList")}</Button></div>}
    </>;
  }

  // The bank chosen reads as it was written, so nothing changes in the field when the list arrives.
  const options: PathOption[] = [
    ...extras.map((choice) => ({ id: EXTRA + choice.value, text: choice.label })),
    ...(isPending && value ? [{ id: value.bank_code, text: value.bank_name }] : []),
    ...banks.map(({ code, label: listedName, aliases = [], former: was }) => code === value?.bank_code
      ? { id: code, text: value.bank_name, content: listedName, also: [listedName, ...aliases], was }
      : { id: code, text: listedName, also: aliases, was }),
    ...(isPending ? [] : [{ id: OTHER, text: t("identifiers.bank.other"), always: true }]),
  ];
  const picker = (id?: string) => <PathPicker
    id={id}
    required={required}
    dense={dense}
    label={label}
    options={options}
    value={extra != null ? EXTRA + extra : value?.bank_code ?? ""}
    names={(typed) => [
      ...extras.filter((choice) => choice.label === typed.trim()).map((choice) => EXTRA + choice.value),
      ...findBanks(banks, typed).map((bank) => bank.code),
    ]}
    onChange={(chosen) => {
      if (chosen === OTHER) { setAsked(true); onChange(null); return; }
      if (chosen.startsWith(EXTRA)) { onExtra?.(chosen.slice(EXTRA.length)); return; }
      const bank = banks.find((b) => b.code === chosen);
      onChange(bank ? { bank_code: bank.code, bank_name: bank.label } : null);
    }}
    onUnknown={(text) => setUnknown(text !== "")}
    empty={isPending ? t("uiCodePicker.loading") : undefined}
    placeholder={t("identifiers.bank.find")}
    openLabel={t("identifiers.bank.open")}
    invalid={error != null}
  />;
  const offered = value === null && extra == null ? bankFor(banks, stored) : undefined;
  return dense ? picker() : <Field label={label} required={required} error={error ?? (unknown ? t("identifiers.bank.which") : undefined)}>{(p) => <div ref={first}>
    {picker(p.id)}
    {offered && <Button variant="ghost" size="sm" onClick={() => { onChange({ bank_code: offered.code, bank_name: offered.label }); document.getElementById(p.id)?.focus(); }}>{t("identifiers.bank.take", { bank: offered.label })}</Button>}
  </div>}</Field>;
}
