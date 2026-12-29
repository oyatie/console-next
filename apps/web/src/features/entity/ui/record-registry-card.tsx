import type { LegalEntity } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { DIRECTOR_ROLE, label, REPRESENTATION } from "../../../lib/labels";
import { FactRow } from "./record-fact-row";
import { officers } from "../domain/view";
import { entityFields } from "./record-entity-fields";
import type { Act } from "./record-revise-sheet";
import s from "./record.module.css";
import { Muted } from "../../../ui/muted/muted";
import { Planned, PlannedRest } from "./planned";
import { rowless, useEntityPlan } from "./use-planned";

/**
 * registry and entity basics (spec S3): what the corporate registry extract says, with incorporation date as correct-only, and the items never asked
 * named with their basis so a reviewer sees they were left out on purpose. For a business without a registry it
 * holds only representation mode and main phone.
 */
export function RegistryCard({ e, act, flat }: { e: LegalEntity; act: Act; flat?: boolean }) {
  const c = e.current;
  const f = entityFields(e);
  const plan = useEntityPlan();
  const people = officers(e);
  const corp = e.biz_kind === "CORPORATION";
  const none = t("entityOps.info.none");
  const fix = { verb: "edit" as const };
  return (
    <section className={flat ? undefined : "card"} aria-labelledby="registry-title">
      <div className={s.cardHead}>
        <h2 id="registry-title" className={s.cardTitle}>{t(corp ? "entityRecord.registry.title" : "entityRecord.registry.titleOther")}</h2>
        {corp && <Muted>{t("entityRecord.registry.basis")}</Muted>}
      </div>
      <div className={s.facts}>
        {/* The optional short and English names, each its own row and its own edit. */}
        {(e.biz_kind === "INDIVIDUAL" || e.registrations.length === 0) && <FactRow label={f.name.label} wide={!flat} action={{ ...fix, onPress: () => act.field(f.name) }}>{c?.name || none}<Planned plan={plan} fact="name" /></FactRow>}
        <FactRow label={f.displayName.label} action={{ ...fix, onPress: () => act.field(f.displayName) }}>{c?.display_name || none}<Planned plan={plan} fact="displayName" /></FactRow>
        <FactRow label={f.englishName.label} action={{ ...fix, onPress: () => act.field(f.englishName) }}>{c?.english_name || none}<Planned plan={plan} fact="englishName" /></FactRow>
        {corp && (
          <FactRow label={t("entityRecord.field.incorporatedOn")} action={{ verb: f.incorporatedOn.empty ? "enter" : "correct", onPress: () => act.field(f.incorporatedOn) }}>
            <span className="num">{c?.incorporated_on ? fmtDate(c.incorporated_on) : none}</span><Planned plan={plan} fact="incorporatedOn" />
          </FactRow>
        )}
        {corp && <FactRow label={t("entityRecord.field.capital")} action={{ ...fix, onPress: () => act.field(f.capital) }}><span className="num">{f.capital.current}</span><Planned plan={plan} fact="capital" /></FactRow>}
        {corp && <FactRow label={t("entityRecord.field.fiscalMonth")} action={{ ...fix, onPress: () => act.field(f.fiscalMonth) }}>{f.fiscalMonth.current}<Planned plan={plan} fact="fiscalMonth" /></FactRow>}
        <FactRow label={t("entityRecord.field.representationMode")} action={{ ...fix, onPress: () => act.field(f.representatives) }}>{c?.representation_mode ? label(REPRESENTATION, c.representation_mode) : none}<Planned plan={plan} fact="representationMode" /></FactRow>
        <FactRow label={t("entityRecord.field.mainPhone")} action={{ ...fix, onPress: () => act.field(f.mainPhone) }}><span className="num">{f.mainPhone.current}</span><Planned plan={plan} fact="mainPhone" /></FactRow>
        {corp && (
          <FactRow label={t("entityRecord.field.directors")} action={c?.directors ? { verb: f.directors.empty ? "enter" : "edit", onPress: () => act.field(f.directors) } : null}>
            {people.map((d, i) => (
              <span key={i} className={s.line}>{d.role ? label(DIRECTOR_ROLE, d.role) : t("entityRecord.field.representatives")} {d.name}{d.appointed_on && <span className={s.sub}> {t("entityRecord.registry.appointed", { date: fmtDate(d.appointed_on) })}</span>}</span>
            ))}
            {c?.directors == null || c.representatives == null ? t("entity.field.restricted") : people.length === 0 ? none : null}
            <Planned plan={plan} fact="directors" />
          </FactRow>
        )}
        {rowless(plan).length > 0 && <FactRow label={t("entityRecord.history.scheduledWhat")}><PlannedRest plan={plan} /></FactRow>}
        <FactRow label={t("entityRecord.registry.notCollected")}>
          <span className={`${s.line} ${s.sub}`}>{t("entityRecord.registry.noRrn")}</span>
          <span className={`${s.line} ${s.sub}`}>{t("entityRecord.registry.noAddress")}</span>
        </FactRow>
        {/* company-05: the number a founding recorded, while no certificate shows it; last, so it never moves the facts above. */}
        {corp && e.registrations.length === 0 && <FactRow label={t("entityRecord.field.crn")}><span className="num">{e.crn?.display ?? none}</span></FactRow>}
      </div>
    </section>
  );
}
