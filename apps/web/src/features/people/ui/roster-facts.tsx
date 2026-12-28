// SPDX-License-Identifier: LicenseRef-Proprietary
import { i18n, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { DateInput } from "../../../ui/date/date-input";
import { Muted } from "../../../ui/muted/muted";
import { FactPicker } from "./fact-picker";
import { InlineField } from "./inline-field";
import type { Card } from "./use-card";
import type { Quick } from "./use-quick";
import { LEAVE_BASES, WORK_ARRANGEMENTS, qualificationNames } from "../domain/roster-facts";

type Facts = NonNullable<Card["personal"]["data"]>;
type Option = { id: string; name: string };

/**
 * The roster facts a client's file carries beside nationality: visa status with its last day, first hire date, annual-leave base date and
 * settlement basis, work arrangement, qualifications and the severance interim-settlement date. Each is a quick edit
 * (no reason asked), cleared by its own control.
 */
export function RosterFacts({ facts, at, manage, quick }: { facts?: Facts; at: string; manage: boolean; quick: Quick }) {
  const none = <Muted>{t("empCard.none")}</Muted>;
  const sending = (k: string) => (quick.pending?.changes && k in quick.pending.changes ? String(quick.pending.changes[k as keyof typeof quick.pending.changes] ?? "") : undefined);
  const save = (key: keyof Facts & string, label: string, value: string | string[] | null, at: string) =>
    quick.save(label, { [key]: value }, { [key]: (facts?.[key] as string | string[] | null | undefined) ?? null }, at);
  const pick = (key: "residence_status" | "leave_settlement_basis" | "work_arrangement", label: string, options: Option[]) => {
    const raw = facts?.[key] ?? "";
    const name = (code: string) => options.find((o) => o.id === code)?.name ?? code;
    return (
      <InlineField key={key} label={label} raw={raw} manage={manage} sending={sending(key)} conflict={quick.conflictFor(label)} at={at} onSave={(v, opened) => save(key, label, v || null, opened)}
        display={(code) => (code ? name(code) : t("empCard.none"))}
        editor={(query, setQuery, commit, close) => <>
          <FactPicker label={label} group={label} query={query} onQueryChange={setQuery} value={raw || null} onChange={(code) => { if (code) commit(code); }} empty={t("uiServerPicker.none")}
            options={options.filter((o) => `${o.id} ${o.name}`.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()))} />
          {raw && <Button variant="ghost" onClick={() => commit("")}>{t("rosterFacts.clear", { field: label })}</Button>}
          <Button variant="ghost" onClick={close}>{t("common.cancel")}</Button>
        </>}>
        {raw ? name(raw) : none}
      </InlineField>
    );
  };
  const day = (key: "residence_end_date" | "first_hire_date" | "leave_base_date" | "severance_interim_date", label: string) => {
    const raw = facts?.[key] ?? "";
    return (
      <InlineField key={key} label={label} raw={raw} manage={manage} sending={sending(key)} conflict={quick.conflictFor(label)} at={at} onSave={(v, opened) => save(key, label, v || null, opened)}
        display={(v) => (v ? fmtDate(v) : t("empCard.none"))}
        editor={(draft, _set, commit, close) => <>
          {/* An unreadable date commits as empty: it is shown as refused and never clears the recorded one. */}
          <DateInput label={label} value={draft} onChange={(v, entered) => { if (v && entered) commit(v); }} />
          {raw && <Button variant="ghost" onClick={() => commit("")}>{t("rosterFacts.clear", { field: label })}</Button>}
          <Button variant="ghost" onClick={close}>{t("common.cancel")}</Button>
        </>}>
        {raw ? fmtDate(raw) : none}
      </InlineField>
    );
  };
  const statuses: Option[] = (facts?.residence_statuses ?? []).map((s) => ({ id: s.code, name: `${i18n.locale === "ko" ? s.label_ko : s.label_en} · ${s.code}` }));
  const names = facts?.qualifications ?? [];
  const qualifications = t("rosterFacts.qualifications");
  return (
    <>
      {pick("residence_status", t("rosterFacts.residenceStatus"), statuses)}
      {(facts?.residence_status || facts?.residence_end_date) && day("residence_end_date", t("rosterFacts.residenceEnd"))}
      {day("first_hire_date", t("rosterFacts.firstHire"))}
      {day("leave_base_date", t("rosterFacts.leaveBase"))}
      {pick("leave_settlement_basis", t("rosterFacts.leaveBasis"), LEAVE_BASES.map((code) => ({ id: code, name: t(`rosterFacts.leaveBasis.${code}`) })))}
      {pick("work_arrangement", t("empCard.f.workForm"), WORK_ARRANGEMENTS.map((code) => ({ id: code, name: t(`attendancePatterns.kind.${code}`) })))}
      <InlineField label={qualifications} raw={names.join(", ")} manage={manage} sending={sending("qualifications")} conflict={quick.conflictFor(qualifications)}
        placeholder={t("rosterFacts.qualifications.hint")}
        at={at}
        onSave={(v, opened) => { const list = qualificationNames(v); save("qualifications", qualifications, list.length ? list : null, opened); }}>
        {names.length ? names.join(", ") : none}
      </InlineField>
      {day("severance_interim_date", t("rosterFacts.severanceInterim"))}
    </>
  );
}
