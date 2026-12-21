// SPDX-License-Identifier: LicenseRef-Proprietary
import { i18n, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { DateInput } from "../../../ui/date/date-input";
import { ServerPicker } from "../../../ui/server-picker/server-picker";
import { Muted } from "../../../ui/muted/muted";
import { InlineField } from "./inline-field";
import type { Card } from "./use-card";
import type { Quick } from "./use-quick";
import { LEAVE_BASES, WORK_ARRANGEMENTS, qualificationNames } from "../domain/roster-facts";

type Facts = NonNullable<Card["personal"]["data"]>;
type Option = { id: string; name: string };

/**
 * The roster facts a client's file carries beside nationality: visa status, first hire date, annual-leave base date and
 * settlement basis, work arrangement, qualifications and the severance interim-settlement date. Each is a quick edit
 * (no reason asked), cleared by its own control.
 */
export function RosterFacts({ facts, manage, quick }: { facts?: Facts; manage: boolean; quick: Quick }) {
  const none = <Muted>{t("empCard.none")}</Muted>;
  const sending = (k: string) => (quick.pending?.changes && k in quick.pending.changes ? String(quick.pending.changes[k as keyof typeof quick.pending.changes] ?? "") : undefined);
  const save = (key: keyof Facts & string, label: string, value: string | string[] | null) =>
    quick.save(label, { [key]: value }, { [key]: (facts?.[key] as string | string[] | null | undefined) ?? null });
  const pick = (key: "residence_status" | "leave_settlement_basis" | "work_arrangement", label: string, options: Option[]) => {
    const raw = facts?.[key] ?? "";
    const name = (code: string) => options.find((o) => o.id === code)?.name ?? code;
    return (
      <InlineField key={key} label={label} raw={raw} manage={manage} sending={sending(key)} conflict={quick.conflictFor(label)} onSave={(v) => save(key, label, v || null)}
        display={(code) => (code ? name(code) : t("empCard.none"))}
        editor={(query, setQuery, commit, close) => <>
          <ServerPicker label={label} group={label} query={query} onQueryChange={setQuery} value={raw || null} onChange={(code) => { if (code) commit(code); }} empty={t("uiServerPicker.none")}
            options={options.filter((o) => `${o.id} ${o.name}`.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()))} />
          {raw && <Button variant="ghost" onClick={() => commit("")}>{t("rosterFacts.clear", { field: label })}</Button>}
          <Button variant="ghost" onClick={close}>{t("common.cancel")}</Button>
        </>}>
        {raw ? name(raw) : none}
      </InlineField>
    );
  };
  const day = (key: "first_hire_date" | "leave_base_date" | "severance_interim_date", label: string) => {
    const raw = facts?.[key] ?? "";
    return (
      <InlineField key={key} label={label} raw={raw} manage={manage} sending={sending(key)} conflict={quick.conflictFor(label)} onSave={(v) => save(key, label, v || null)}
        display={(v) => (v ? fmtDate(v) : t("empCard.none"))}
        editor={(draft, _set, commit, close) => <>
          {/* An unreadable date commits as empty: it is shown as refused and never clears the recorded one. */}
          <DateInput label={label} value={draft} onChange={(v) => { if (v) commit(v); }} />
          {raw && <Button variant="ghost" onClick={() => commit("")}>{t("rosterFacts.clear", { field: label })}</Button>}
          <Button variant="ghost" onClick={close}>{t("common.cancel")}</Button>
        </>}>
        {raw ? fmtDate(raw) : none}
      </InlineField>
    );
  };
  // Whether a salary bank account is on file, as payroll reads it; no number is taken. The employee is told.
  const bank = t("rosterFacts.bankAccount");
  const banked = facts?.bank_account_registered ?? false;
  const bankText = (on: boolean) => t(on ? "rosterFacts.bankAccount.registered" : "rosterFacts.bankAccount.missing");
  const statuses: Option[] = (facts?.residence_statuses ?? []).map((s) => ({ id: s.code, name: `${i18n.locale === "ko" ? s.label_ko : s.label_en} · ${s.code}` }));
  const names = facts?.qualifications ?? [];
  const qualifications = t("rosterFacts.qualifications");
  return (
    <>
      {pick("residence_status", t("rosterFacts.residenceStatus"), statuses)}
      {day("first_hire_date", t("rosterFacts.firstHire"))}
      {day("leave_base_date", t("rosterFacts.leaveBase"))}
      {pick("leave_settlement_basis", t("rosterFacts.leaveBasis"), LEAVE_BASES.map((code) => ({ id: code, name: t(`rosterFacts.leaveBasis.${code}`) })))}
      {pick("work_arrangement", t("empCard.f.workForm"), WORK_ARRANGEMENTS.map((code) => ({ id: code, name: t(`attendancePatterns.kind.${code}`) })))}
      <InlineField label={qualifications} raw={names.join(", ")} manage={manage} sending={sending("qualifications")} conflict={quick.conflictFor(qualifications)}
        placeholder={t("rosterFacts.qualifications.hint")}
        onSave={(v) => { const list = qualificationNames(v); save("qualifications", qualifications, list.length ? list : null); }}>
        {names.length ? names.join(", ") : none}
      </InlineField>
      {day("severance_interim_date", t("rosterFacts.severanceInterim"))}
      <InlineField label={bank} raw={String(banked)} manage={manage && !!facts} sending={sending("bank_account_registered")} conflict={quick.conflictFor(bank)}
        onSave={(v) => quick.save(bank, { bank_account_registered: v === "true" }, { bank_account_registered: banked })}
        display={(v) => bankText(v === "true")}
        editor={(_draft, _set, commit, close) => <>
          <Button onClick={() => commit("true")}>{bankText(true)}</Button>
          <Button onClick={() => commit("false")}>{bankText(false)}</Button>
          <Button variant="ghost" onClick={close}>{t("common.cancel")}</Button>
        </>}>
        {bankText(banked)}
      </InlineField>
    </>
  );
}
