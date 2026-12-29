import { useState } from "react";
import type { LegalEntity, Workplace } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { INSURANCE_STATUS, INSURER, label } from "../../../lib/labels";
import { phoneE164, toDomestic, validEmail } from "../../../lib/pure/formats";
import { lacksDistrict } from "../../../reference/entity/domain/address";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { EntityError } from "./entity-error";
import { Button, Form } from "../../../ui/button/button";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { DateField } from "../../../ui/date/date-field";
import { ChangeRows } from "../../../ui/change-rows/change-rows";
import { Dialog } from "../../../ui/dialog";
import { ENTITY_READS, readVersion, reviseInsurance, reviseWorkplace, stepKey, unserved } from "../api";
import { openingOf, workplaceInput } from "../domain/view";
import { toAddr, toKr } from "../domain/record-values";
import { InfoField, type InfoDraft, type InfoKey } from "./workplace-edit-fields";
import { INFO_LABEL } from "../present";
import { PathNote } from "../../../ui/record-actions/record-actions";
import { changedRows, insuranceProblems, insurerChange, reachesUntil, recordedRows, type WorkplaceDraft } from "../domain/workplace";
import { editedState } from "../domain/workplace-change";
import { InsuranceFields } from "./insurance-fields";

/** The insurance changes already planned: the fields below stand for today, and a change dated later builds on these. */
function ScheduledInsurance({ w }: { w: Workplace }) {
  const planned = [...w.insurance.filter((r) => r.before_first_record), ...(w.insurance_scheduled ?? [])];
  return planned.length > 0 && (
    <ChangeRows
      label={t("entityRecord.history.scheduledWhat")}
      items={planned.map((r) => ({
        id: `${r.insurer}${r.effective_from}`,
        subject: t("entityOps.insurance.from", { date: fmtDate(r.effective_from), insurer: label(INSURER, r.insurer) }),
        after: [label(INSURANCE_STATUS, r.status), r.mgmt_no?.display].filter(Boolean).join(" · "),
      }))}
    />
  );
}

const REASONS = ["RENAME", "CONTACT_CHANGE", "INSURANCE_ESTABLISHED", "INSURANCE_NUMBER", "ENTRY_CORRECTION"] as const;

/**
 * A dated change to one fact of a workplace (record-actions §3: the row's edit edits only that row's value): its name,
 * representative, main product, a contact or the mailing address, from a chosen date, with a reason; its insurance relations
 * alike. A correction is of the state in force, so it takes that state's date and asks none. The opening date is only ever
 * corrected, and in setup (owner) every fact other than insurance is fixed as entered: neither asks a date or a reason.
 * `clear` opens the mailing address already emptied. The workplace revision carries its whole state with the one edit
 * applied; insurance changes go as their own revision.
 */
export function WorkplaceEdit(props: { e: LegalEntity; w: Workplace; field: InfoKey | "insurance"; clear?: boolean; setup: boolean; onClose: () => void }) {
  // What the form was opened on (see EntityEdit): a refetch while it is open never turns typed fields into changes.
  const [{ e, w, field, clear }] = useState(props);
  const { onClose } = props;
  const today = todayKst();
  const c = w.current;
  // A workplace the import drafted may have no opening date or address yet: each fact is still edited on its own.
  const base = workplaceInput(e, w);
  const entered = openingOf(w).entered;
  const [d, setD] = useState<InfoDraft>(() => ({
    name: base?.name ?? "", representative: base?.representative_name ?? "", product: base?.main_product ?? "",
    phone: base?.phone ? toDomestic(base.phone) : "", fax: base?.fax ? toDomestic(base.fax) : "", email: base?.email ?? "",
    // An opening date nobody entered (during setup, the day the workplace was saved) is entered from blank.
    mail: toAddr(c?.mail_address), openedOn: field === "openedOn" && !entered ? "" : (base?.opened_on ?? ""),
    ...(clear && field !== "insurance" ? { [field]: field === "mail" ? null : "" } : {}),
  }));
  const set = <K extends keyof InfoDraft>(k: K, v: InfoDraft[K]) => setD((x) => ({ ...x, [k]: v }));
  const { name, phone, email } = d;
  const info = base && {
    ...base,
    name: name.trim(),
    representative_name: d.representative.trim() || null,
    main_product: d.product.trim() || null,
    phone: phone ? phoneE164(phone) : null,
    fax: d.fax ? phoneE164(d.fax) : null,
    email: email.trim() || null,
    mail_address: toKr(d.mail, c?.mail_address),
    opened_on: d.openedOn || undefined,
  };
  const firstEntry = field === "openedOn" && (!base?.opened_on || !entered);
  // Insurance relations keep their own dated chain, so they still ask in setup.
  const asEntered = field === "openedOn" || (props.setup && field !== "insurance");
  const before = recordedRows(w.insurance);
  const [ins, setIns] = useState<Pick<WorkplaceDraft, "insurance" | "rows">>({ insurance: "PER_INSURER", rows: before });
  const [from, setFrom] = useState("");
  const [reason, setReason] = useState<string | null>(null);
  // A state already planned holds the uncorrected value from its day on, so with one the date is asked.
  const planned = w.scheduled?.at(-1)?.effective_from;
  const notBefore = field === "insurance" ? undefined : planned;
  const inPlace = asEntered || (reason === "ENTRY_CORRECTION" && field !== "insurance" && !planned);
  const changed = changedRows(before, ins, from, w.insurance_scheduled);
  const problems = insuranceProblems({ ...ins, rows: changed }, true);
  const contact = Boolean(base && info && JSON.stringify({ ...info, mail_address: info.mail_address ?? null }) !== JSON.stringify({ ...base, mail_address: base.mail_address ?? null }));
  // The insurance revision is a requested path: where the server does not serve it, the numbers are not offered as
  // an edit (they would not be recorded), and the other fields still save on their own.
  const [insuranceUnserved, setInsuranceUnserved] = useState(false);
  const insured = field === "insurance" && !insuranceUnserved && changed.length > 0;
  const save = useCommand({
    run: async (_: undefined, key: string) => {
      const dated = {
        // The newest record holds the opening date for every state, so with one planned the correction goes there.
        effective_from: inPlace ? ((field === "openedOn" && planned) || (c?.effective_from ?? today)) : from,
        reason_code: asEntered ? "ENTRY_CORRECTION" : reason!,
        expected_version: readVersion(w),
      };
      // Insurance first: when it cannot be recorded, nothing else is half-saved.
      if (insured)
        await reviseInsurance(stepKey(key, 1), w.id, { ...dated, expected_version: w.insurance_version ?? 0, insurers: changed.map((r) => insurerChange(before, r, from)) }).catch((x: unknown) => {
          if (unserved(x)) setInsuranceUnserved(true);
          throw x;
        });
      if (contact && info && base) await reviseWorkplace(key, w.id, { ...editedState(workplaceInput(e, w, dated.effective_from), base, info), ...dated });
    },
    invalidates: ENTITY_READS,
    // Closes once the record has re-read (as the suspend and move sheets do): each fact is its own sheet, so the next one is
    // opened on the version this save made, never refused 409 against it.
    settle: true,
    announce: () => (firstEntry ? t("entityRecord.revise.entered", { field: INFO_LABEL.openedOn() }) : t("workplace.edit.saved", { name: name.trim() })),
    onSuccess: onClose,
  });
  const valid = name.trim() !== "" && !lacksDistrict(d.mail) && !(phone && !phoneE164(phone)) && !(d.fax && !phoneE164(d.fax)) && !(email && !validEmail(email)) && (d.openedOn !== "" || (field !== "openedOn" && !base?.opened_on)) && (field !== "insurance" || insuranceUnserved || Object.keys(problems).length === 0);
  const ready = (contact || insured) && valid && (inPlace || (from !== "" && !(notBefore && from < notBefore) && reason !== null));
  const until = insured ? reachesUntil(changed, from) : undefined;
  const note = !(contact || insured) ? t("entity.edit.nothing") : until && t("entityOps.insurance.until", { date: fmtDate(until) });
  const saveLabel = t(firstEntry ? "composer.verb.enter" : "entity.edit.save");
  return (
    <Dialog open title={t("uiRecordActions.of", { field: field === "insurance" ? t("workplace.field.insurance") : INFO_LABEL[field](), verb: t(clear ? "uiRecordActions.end.clear" : firstEntry ? "composer.verb.enter" : field === "openedOn" ? "uiRecordVerbs.verb.correct" : "uiRecordActions.edit") })} onClose={onClose}>
      <Form className="form" onSubmit={() => ready && save.mutate(undefined)}>
        {field !== "insurance" ? (
          base && <InfoField only={field} d={d} set={set} today={today} openedFrom={entered ? (c?.opened_on ?? "") : ""} />
        ) : insuranceUnserved ? (
          <p className="alert" role="status">{t("workplace.edit.insuranceNotKept")}</p>
        ) : (
          <>
            <ScheduledInsurance w={w} />
            <InsuranceFields d={ins} set={(k, v) => setIns((x) => ({ ...x, [k]: v }))} problem={(k) => problems[k]} today={today} />
          </>
        )}
        {!asEntered && (
          <div className="grid-3">
            <ChoiceField label={t("entity.edit.reason")} required options={REASONS.map((r) => ({ value: r, label: t(`workplace.reason.${r}`) }))} value={reason} onChange={setReason} />
            {!inPlace && <DateField label={t("entity.edit.from")} required value={from} onChange={setFrom} today={today} minFrom={notBefore ? { date: notBefore, reason: t("entityRecord.revise.beforeScheduled", { date: fmtDate(notBefore) }) } : undefined} />}
          </div>
        )}
        {note && <p className="muted">{note}</p>}
        <PathNote path={firstEntry ? props.setup ? "setup" : "revision" : field === "openedOn" ? "correction" : props.setup ? "setup" : reason === "ENTRY_CORRECTION" ? "correction" : "revision"} />
        {!unserved(save.error) && <EntityError error={save.error} planned={planned} />}
        <div className="form__actions">
          <Button onClick={onClose}>{t("common.back")}</Button>
          {ready ? <Button type="submit" variant="primary" disabled={save.isPending}>{saveLabel}</Button> : <DisabledReason layout="inline" reason={t(inPlace ? "entity.edit.notReady.asEntered" : "entity.edit.notReady")} control={(p) => <Button variant="primary" {...p}>{saveLabel}</Button>} />}
        </div>
      </Form>
    </Dialog>
  );
}
