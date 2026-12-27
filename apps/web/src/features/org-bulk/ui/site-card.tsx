import { ORG_BULK_SITE_STATE } from "../../../lib/labels";
import { t } from "@console/i18n";
import { AddressField } from "../../../ui/address-field/address-field";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { DateField } from "../../../ui/date/date-field";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { todayKst } from "../../../lib/pure/today";
import { useAddressSearch } from "../../../reference/entity/ui/use-address-search";
import { lacksDistrict } from "../../../reference/entity/domain/address";
import { answered, openQuestions, type SiteAnswers } from "../domain/ops";
import s from "./bulk.module.css";

/**
 * The questions a new workplace answers before any commit (S7 paste and import, R10, R12): withholding tax and social insurance with
 * nothing preselected, the main workplace when its numbers are shared, and the address and opening date the server
 * still requires of a workplace without a certificate. In setup each may stay open: what is answered goes with the workplace.
 */
export function SiteCard({ name, value, onChange, mains, setup = false }: {
  name: string;
  value: SiteAnswers;
  onChange: (v: SiteAnswers) => void;
  /** The same legal entity's existing workplace that can hold the shared numbers. */
  mains: readonly { id: string; name: string }[];
  setup?: boolean;
}) {
  const set = <K extends keyof SiteAnswers>(k: K, v: SiteAnswers[K]) => onChange({ ...value, [k]: v });
  const addr = useAddressSearch();
  const open = openQuestions(value, setup);
  return (
    <section className={`card ${s.card}`} aria-label={t("orgBulk.site.title", { name })}>
      <h2 className={s.cardHead}>
        {t("orgBulk.site.title", { name })}
        {(open > 0 || answered(value)) && <Chip tone={ORG_BULK_SITE_STATE.tone?.[open ? "open" : "done"]}>{open ? t("orgBulk.site.open", { count: open }) : t("orgBulk.site.done")}</Chip>}
      </h2>
      <ChoiceField
        label={t("orgBulk.site.withholding")}
        required={!setup}
        options={(["HEAD", "OWN"] as const).map((v) => ({ value: v, label: t(`orgBulk.site.withholding.${v}`) }))}
        value={value.withholding}
        onChange={(v) => set("withholding", v as SiteAnswers["withholding"])}
      />
      <ChoiceField
        label={t("orgBulk.site.insurance")}
        required={!setup}
        options={(["LATER", "MAIN", "NONE"] as const).map((v) => ({ value: v, label: t(`orgBulk.site.insurance.${v}`) }))}
        value={value.insurance}
        onChange={(v) => onChange({ ...value, insurance: v as SiteAnswers["insurance"], mainWorkplaceId: null })}
      />
      <DisabledReason control={(p) => <Button {...p}>{t("orgBulk.site.insurance.PER")}</Button>} reason={t("orgBulk.site.insurance.perLater")} layout="inline" />
      {value.insurance === "MAIN" &&
        (mains.length ? (
          <ChoiceField
            label={t("orgBulk.site.main")}
            required={!setup}
            options={mains.map((m) => ({ value: m.id, label: m.name }))}
            value={value.mainWorkplaceId}
            onChange={(v) => set("mainWorkplaceId", v)}
          />
        ) : (
          <p className={s.danger}>{t("orgBulk.site.noMain")}</p>
        ))}
      <AddressField
        label={t("orgBulk.site.address")}
        required={!setup}
        value={value.address}
        onChange={(v) => set("address", v && addr.withCodes(v))}
        query={addr.query}
        onQueryChange={addr.setQuery}
        hits={addr.hits}
        loading={addr.loading}
        problem={addr.problem}
        error={lacksDistrict(value.address) ? t("uiAddressField.noDistrict") : undefined}
      />
      <DateField label={t("orgBulk.site.openedOn")} required={!setup} value={value.openedOn} onChange={(v) => set("openedOn", v)} today={todayKst()} />
    </section>
  );
}
