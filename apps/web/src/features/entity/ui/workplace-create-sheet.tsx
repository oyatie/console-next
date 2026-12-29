import { useId, useState } from "react";
import { Lock, MapPin } from "lucide-react";
import type { LegalEntity, WorkplaceKind } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { EntityError } from "./entity-error";
import { AddressField } from "../../../ui/address-field/address-field";
import { Button } from "../../../ui/button/button";
import { DateField } from "../../../ui/date/date-field";
import { Field, TextInput } from "../../../ui/field/field";
import { Sheet } from "../../../ui/sheet/sheet";
import { placesFrom } from "../domain/record-values";
import { addressLine, workplaceName } from "../domain/view";
import { entityName } from "../../../reference/entity/domain/names";
import { DistrictPick } from "./district-pick";
import { useAddressSearch } from "./use-ref";
import { KindChoice } from "./workplace-kind-choice";
import { RegistrationChoice } from "./workplace-registration-choice";
import { StatutoryChoices } from "./workplace-statutory-choices";
import { useWorkplaceCreate, type WorkplaceCreate } from "./use-workplace-create";
import css from "../../../reference/org/ui/structure.module.css";

/**
 * add workplace (S5-create): one wide sheet over the chart. The legal entity is where it was opened; nothing is preselected,
 * and the foot says what is still missing until name, kind, withholding and social insurance are answered.
 */
export function WorkplaceCreateSheet({ e, kinds, setup, onClose, onSaved }: { e: LegalEntity; kinds?: readonly WorkplaceKind[]; setup: boolean; onClose: () => void; onSaved: (id: string, another: boolean) => void }) {
  // the kind list is ENT-KIND (MR-19); a server without it (or a failed read) saves without a kind and the section is not drawn.
  const kindsServed = kinds !== undefined;
  const search = useAddressSearch();
  const c = useWorkplaceCreate(e, { kinds: kindsServed, setup, onSaved: (id, another) => {
    if (another) search.setQuery("");
    onSaved(id, another);
  } });
  const head = e.workplaces.find((w) => w.id === e.head_office_workplace_id);
  // org-18: a sibling with the same name is named as it is typed (two identical names cannot be told apart in pickers).
  const [workplaces, setWorkplaces] = useState(e.workplaces);
  if (!c.save.isPending && workplaces !== e.workplaces) setWorkplaces(e.workplaces);
  const typed = c.w.name.trim();
  const twin = typed ? workplaces.find((x) => !x.closed_on && x.current?.name.trim() === typed) : undefined;
  return (
    <Sheet
      open
      size="lg"
      kicker={<><MapPin size={14} aria-hidden />{t("workplace.create.kicker", { entity: entityName(e) })}</>}
      title={t("workplace.add")}
      onClose={onClose}
      pending={c.save.isPending}
      notice={<EntityError error={c.save.error} />}
      consequence={<Foot c={c} e={e} setup={setup} />}
      actions={<Actions c={c} onClose={onClose} />}
    >
      <div className={css.two}>
        <Field label={t("workplace.field.name")} required warning={twin ? t("entityOps.create.twin", { name: typed, address: addressLine(twin.current?.address) || t("entityOps.info.none") }) : undefined}>
          {(p) => <TextInput {...p} maxLength={200} placeholder={t("workplace.create.namePlaceholder")} value={c.w.name} onChange={(x) => c.set("name", x.target.value)} />}
        </Field>
        {c.asks.openedOn && <DateField label={t("workplace.field.openedOn")} required={!setup} value={c.w.openedOn} onChange={(v) => c.set("openedOn", v)} today={c.today}  />}
      </div>
      {kinds && <KindChoice kinds={kinds} value={c.kind} onChange={c.setKind} headOffice={head ? workplaceName(head) : undefined} />}
      <RegistrationChoice e={e} c={c} />
      {c.asks.address && (
        <AddressField label={t("workplace.create.address")} required value={c.w.address} onChange={(v) => c.set("address", v && search.withCodes(v))} query={search.query} onQueryChange={search.setQuery} hits={search.hits} loading={search.loading} problem={search.problem}>
          <DistrictPick a={c.w.address} onChange={(a) => c.set("address", a)} />
        </AddressField>
      )}
      <StatutoryChoices e={e} c={c} />
    </Sheet>
  );
}

const FOOT_ID = "workplace-create-reason";

function Foot({ c, e, setup }: { c: WorkplaceCreate; e: LegalEntity; setup: boolean }) {
  if (!c.ready) {
    // company-38: the foot names exactly what is still open, so it never disagrees with the subtitle.
    const open = [
      c.missing.name && t("workplace.field.name"),
      c.problems.openedOn && t("workplace.field.openedOn"),
      c.missing.kind && t("workplace.create.kind"),
      c.missing.withholding && t("workplace.create.withholding"),
      c.missing.insurance && t("workplace.field.insurance"),
      c.problems.headOffice && t(e.biz_kind === "CORPORATION" ? "workplace.field.headOffice" : "workplace.field.mainPlace"),
      c.problems.notRegisteredReason && t("workplace.field.notRegisteredReason"),
      c.problems.address && t("workplace.create.address"),
    ].filter(Boolean);
    return (
      <span id={FOOT_ID} className={css.footReason}>
        <Lock size={14} aria-hidden />
        {open.length ? t("entityOps.create.open", { items: open.join(" · ") }) : t("workplace.create.fixFirst")}
      </span>
    );
  }
  const opens = c.asks.openedOn && c.w.openedOn;
  const future = opens && opens > c.today;
  // What the opening date decides: nobody is placed, and so paid, here before it.
  const places = opens && !setup ? placesFrom(e, opens) : undefined;
  const todo = [
    c.mode === "LATER" && t("workplace.create.todo.registration"),
    c.mode === "LATER" && c.w.address && !c.w.address.verified && t("workplace.create.todo.addressVerify"),
    c.ins === "ALL_ESTABLISHED_NUMBERS_LATER" && t("workplace.create.todo.numbers"),
    c.mode === "LATER" && !c.w.openedOn && t("workplace.create.todo.opened"),
  ].filter(Boolean);
  // In setup what is unanswered is saved as not entered, beside what was answered: named here so nothing is left out unseen.
  const blank = c.complete ? [] : [
    c.notEntered.kind && t("workplace.create.kind"),
    c.notEntered.address && t("workplace.create.address"),
    c.notEntered.openedOn && t("workplace.field.openedOn"),
    c.notEntered.withholding && t("workplace.create.withholding"),
    c.notEntered.headOffice && t(e.biz_kind === "CORPORATION" ? "workplace.field.headOffice" : "workplace.field.mainPlace"),
    c.notEntered.insurance && t("workplace.field.insurance"),
  ].filter(Boolean);
  return (
    <>
      <span>{future ? t("workplace.create.consequenceFuture", { entity: entityName(e), name: c.w.name.trim(), date: fmtDate(c.w.openedOn) }) : t("workplace.create.consequence", { entity: entityName(e), name: c.w.name.trim() })}{places !== undefined && ` ${places ? t("workplace.create.placesFrom", { date: fmtDate(places) }) : t("workplace.create.placesFromSaved")}`}</span>
      <span className="muted">
        {blank.length > 0 ? t("workplace.create.notEntered", { items: blank.join(" · ") }) : todo.length > 0 && t("workplace.create.todo", { items: todo.join(" · ") })}
        {setup && ` ${t("workplace.create.undoable")}`}
      </span>
    </>
  );
}

function Actions({ c, onClose }: { c: WorkplaceCreate; onClose: () => void }) {
  const id = useId();
  return (
    <>
      <Button onClick={onClose}>{t("orgStructure.cancel")}</Button>
      {c.ready && <Button id={`${id}-another`} onClick={() => c.save.mutate(true)}>{t("workplace.create.another")}</Button>}
      {c.ready ? (
        <Button variant="primary" onClick={() => c.save.mutate(false)}>{t("workplace.add")}</Button>
      ) : (
        <Button variant="primary" aria-disabled aria-describedby={FOOT_ID} onClick={() => undefined}>{t("workplace.add")}</Button>
      )}
    </>
  );
}
