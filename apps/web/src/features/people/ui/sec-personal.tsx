import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Pencil } from "lucide-react";
import { ID_TYPE, label } from "../../../lib/labels";
import { Button } from "../../../ui/button/button";
import { FieldMark, FieldRow } from "../../../ui/record/field-row";
import { RecordSection } from "../../../ui/record/record-section";
import { rrnStatusQuery } from "../api/record";
import { InlineField } from "./inline-field";
import { FieldValue } from "./field-value";
import type { Card } from "./use-card";
import type { Quick } from "./use-quick";
import s from "./card.module.css";
import { RrnField } from "./rrn-field";
import { BankAccountField } from "./bank-account-field";
import { EmergencyContacts } from "./emergency-contacts";
import { PhotoRow } from "./photo-row";
import { Muted } from "../../../ui/muted/muted";
import { useFactPicker } from "./use-fact-picker";
import { NationalityField } from "./nationality-field";
import { RosterFacts } from "./roster-facts";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { RosterFieldSection } from "./roster-field-section";

const SEX = { MALE: "empCard.sex.MALE", FEMALE: "empCard.sex.FEMALE" } as const;

/**
 * 1 personal (E2): name, Hanja and English, sex, birth date, resident registration number, address, contacts, nationality, the roster
 * facts a client's file carries (visa status, first hire, leave base and settlement, work pattern, qualifications, severance interim
 * settlement), the items never collected, photo.
 * Each field carries its class's mark: edit (change or correction), correction only, correction only, two people, quick edit.
 */
export function SecPersonal({ c, quick, onFix }: { c: Card; quick: Quick; onFix: (field: string) => void }) {
  const rrnRead = useQuery({ ...rrnStatusQuery(c.e.id), enabled: c.readable, retry: false });
  const { e, d } = c;
  const p = c.personal.data;
  const r = c.register.data;
  const facts = c.editable && !!p;
  useFactPicker(facts);
  const f = c.facts.data;
  const who = `${e.name} ${e.employee_number ?? ""}`.trim();
  const sending = (k: string) => (quick.pending?.changes && k in quick.pending.changes ? String(quick.pending.changes[k as keyof typeof quick.pending.changes] ?? "") : undefined);
  const none = <Muted>{t("empCard.none")}</Muted>;
  const nameEn = p?.name_en;
  // No profile: the phone kept on the person (an import without an employment type).
  const phone = (d.employment ?? d.pending_employment)?.phone_e164 ?? d.phone_e164;
  return (
    <RecordSection
      id="s1"
      no={1}
      title={t("empCard.sec.personal")}
      meta={t("empCard.personal.basis")}
      two
      tools={c.editable && <Button variant="ghost" onClick={() => onFix("multi")}><Pencil size={14} aria-hidden /> {t("empCard.multi")}</Button>}
    >
      <FieldRow id="f-name" no="1" label={t("empCard.f.name")} mark={c.editable && <FieldMark kind="rc" field={t("empCard.f.name")} onPress={() => onFix("name")} />}>{e.name}</FieldRow>
      <InlineField
        manage={c.editable}
        conflict={quick.conflictFor(t("empCard.f.nameEn"))}
        label={t("empCard.f.nameAlt")}
        raw={nameEn ?? ""}
        sending={sending("name_en")}
        placeholder={t("empCard.f.nameEn.hint")}
        at={c.at} onSave={(v, at) => quick.save(t("empCard.f.nameEn"), { name_en: v || null }, { name_en: nameEn ?? null }, at)}
      >
        {[p?.name_hanja, nameEn].filter(Boolean).join(" · ") || none}
      </InlineField>
      <FieldRow id="f-sex" no="2" label={t("empCard.f.sex")} mark={c.editable && <FieldMark kind="cor" field={t("empCard.f.sex")} onPress={() => onFix("sex")} />}>
        {r?.sex ? t(SEX[r.sex]) : <span className={s.warn}>{t("empCard.missing")}</span>}
      </FieldRow>
      <FieldRow id="f-birth_date" no="3" label={t("empCard.f.birth")}  mark={c.editable && <FieldMark kind="corTwo" field={t("empCard.f.birth")} onPress={() => onFix("birth_date")} />}>
        {f?.birth_date ? <FieldValue employeeId={e.id} allowed={c.readable} fieldCode="BIRTH_DATE" masked={f.birth_date} field={t("empCard.f.birth")} who={who} /> : <span className={s.warn}>{t("empCard.missing")}</span>}
      </FieldRow>
      <RrnField employeeId={e.id} employeeStatus={e.status} idType={f?.id_type} who={who} q={rrnRead} readable={c.readable} editable={c.editable}>
        {c.readable && <Link className={s.link} to="/people/$id/identifiers" params={{ id: e.id }}>{t("empCard.rrn.open")}</Link>}
      </RrnField>
      <BankAccountField employeeId={e.id} who={who} />
      <FieldRow id="f-address" no="4" label={t("empCard.f.address")} mark={c.editable && <FieldMark kind="rc" field={t("empCard.f.address")} onPress={() => onFix("address")} />}>
        {r?.address ? <FieldValue employeeId={e.id} allowed={c.readable} fieldCode="ADDRESS" masked={r.address} field={t("empCard.f.address")} who={who} /> : <span className={s.warn}>{t("empCard.missing")}</span>}
      </FieldRow>
      {/* Phone and personal email arrive as the server's mask: the editor opens on it, and no undo writes back a value never read. */}
      <InlineField manage={c.editable} conflict={quick.conflictFor(t("empCard.f.phone"))} label={t("empCard.f.phone")} raw={phone ?? ""} sending={sending("phone")} at={c.at} onSave={(v, at) => quick.save(t("empCard.f.phone"), { phone: v }, {}, at)}>
        {phone ? <FieldValue employeeId={e.id} allowed={c.readable} fieldCode="PHONE" masked={phone} field={t("empCard.f.phone")} who={who} /> : none}
      </InlineField>
      <InlineField manage={c.editable} conflict={quick.conflictFor(t("empCard.f.workEmail"))} label={t("empCard.f.workEmail")} raw={e.work_email ?? ""} sending={sending("work_email")} at={c.at} onSave={(v, at) => quick.save(t("empCard.f.workEmail"), { work_email: v || null }, { work_email: e.work_email ?? null }, at)}>
        {e.work_email ?? none}
      </InlineField>
      <InlineField manage={c.editable} conflict={quick.conflictFor(t("empCard.f.personalEmail"))} label={t("empCard.f.personalEmail")} raw={p?.personal_email ?? ""} sending={sending("personal_email")} at={c.at} onSave={(v, at) => quick.save(t("empCard.f.personalEmail"), { personal_email: v || null }, {}, at)}>
        {p?.personal_email ? <FieldValue employeeId={e.id} allowed={c.readable} fieldCode="PERSONAL_EMAIL" masked={p.personal_email} field={t("empCard.f.personalEmail")} who={who} /> : none}
      </InlineField>
      <EmergencyContacts c={c} quick={quick} />
      <InlineField manage={c.editable} conflict={quick.conflictFor(t("empCard.f.registerNote"))} label={t("empCard.f.registerNote")} raw={r?.register_note ?? ""} sending={sending("register_note")} placeholder={t("empCard.f.registerNote.hint")} at={c.at} onSave={(v, at) => quick.save(t("empCard.f.registerNote"), { register_note: v || null }, { register_note: r?.register_note ?? null }, at)}>
        {r?.register_note ?? none}
      </InlineField>
      <NationalityField facts={p} manage={facts} conflict={quick.conflictFor(t("empCard.f.nationality"))} sending={sending("nationality")}
        at={c.at} onSave={(v, at) => quick.save(t("empCard.f.nationality"), { nationality: v || null }, { nationality: p?.nationality ?? null }, at)}>
        {f?.id_type && ` · ${label(ID_TYPE, f.id_type)}`}
      </NationalityField>
      <RosterFacts facts={p} at={c.at} manage={facts} quick={quick} />
      <FieldRow label={t("empCard.f.notCollected")} >
        <Muted>{t("empCard.notCollected")}</Muted>
      </FieldRow>
      <PhotoRow c={c} quick={quick} />
      {useReleaseToggle("hr-custom-fields") ? <RosterFieldSection c={c} section="PERSONAL" /> : null}
    </RecordSection>
  );
}
