import { useRef, useState } from "react";
import { Link } from "@tanstack/react-router";
import { Eye, FilePlus2, FileText, MoreHorizontal, Plus } from "lucide-react";
import type { BusinessRegistration, LegalEntity } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { BIZ_KIND, ISSUE_REASON, label, labeled, RECORD_STATUS, TAX_TYPE } from "../../../lib/labels";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { MenuButton } from "../../../ui/menu/menu-button";
import { plannedRegistration, type RegistrationState } from "../domain/planned";
import { addressLine, samePlace } from "../domain/view";
import { reviseRegistration } from "../api";
import { registrationFacts } from "./planned-facts";
import { Planned, PlannedOutcome, PlannedRest } from "./planned";
import { rowless, useEntityPlan, usePlanned } from "./use-planned";
import { SuspendedSince } from "./suspended-since";
import { unattached } from "../domain/attach";
import { FactRow } from "./record-fact-row";
import { entityFields } from "./record-entity-fields";
import { registrationFields } from "./record-registration-fields";
import type { Act } from "./record-revise-sheet";
import type { FieldSpec } from "./record-revise-sheet";
import { useRecordLock } from "./use-record-lock";
import { VoidRegistration } from "./void-registration";
import { RegistrationStatusSheet } from "./workplace-status";
import { AttachHost } from "./workplace-attach-sheet";
import s from "./record.module.css";
import { NtsCheck } from "./nts-check";
import { Muted } from "../../../ui/muted/muted";

/**
 * A business registration certificate as printed (form 7 (2)): items 1-11 in their numbers, each with its verb. The numbers
 * that identify (the registration number, item 4 the CRN) only offer their governed correction path.
 */
export function CertCard({ e, r, act, operating, onOriginal, verbsPending = false, showCheck = false, flat }: {
  e: LegalEntity; r: BusinessRegistration; act: Act; operating: boolean; onOriginal?: () => void; showCheck?: boolean; flat?: boolean;
  /** The reads that decide the head's verbs (the documents read, the reader's access read) have not first answered. */
  verbsPending?: boolean;
}) {
  const c = r.current;
  const f = registrationFields(r);
  const ef = entityFields(e);
  const company = useEntityPlan();
  const plan = usePlanned<RegistrationState>({
    e, kind: "registration", record: r, shows: (state) => registrationFacts(e, r, state),
    again: (key, day, version) => { const body = plannedRegistration(e, r.id, day, version); return body && reviseRegistration(key, r.id, body); },
  });
  const corp = e.biz_kind === "CORPORATION";
  const name = e.biz_kind === "INDIVIDUAL" ? f.tradeName : ef.name;
  const holder = e.workplaces.find((w) => w.id === r.holder_workplace_id);
  const title = t(holder?.is_head_office ? "entityRecord.cert.titleHead" : "entityRecord.cert.title");
  const status = c ? labeled(RECORD_STATUS, c.status) : null;
  const reps = e.current?.representatives;
  // company-06: suspension / resumption of this certificate, offered on an open record only.
  const [statusing, setStatusing] = useState(false);
  const [voiding, setVoiding] = useState(false);
  const voidTrigger = useRef<HTMLButtonElement>(null);
  const lock = useRecordLock();
  const locked = lock !== null;
  // The head's verbs show together once the documents and access reads have answered: the original's verb landing
  // beside the others pushed them aside (101 px), as the others landing around it pushed it. A failed access read leaves
  // the original, which needs no phase, in reach.
  const verbs = !verbsPending;
  const open = verbs && !locked && c && c.status !== "CLOSED";
  const suspended = c?.status === "SUSPENDED";
  const none = t("entityOps.info.none");
  const fix = <V,>(spec: FieldSpec<V>) => ({ verb: spec.empty ? ("enter" as const) : ("edit" as const), onPress: () => act.field(spec) });
  const idAction = (field: "brn" | "crn") => ({ verb: "correct" as const, onPress: () => act.identifier(field, r.id) });
  return (
    <section className={flat ? undefined : "card"} aria-labelledby={`cert-${r.id}`}>
      <div className={s.cardHead}>
        <FileText size={16} aria-hidden />
        <h2 id={`cert-${r.id}`} className={s.cardTitle}>{title}</h2>
        <span className="code">{r.brn?.display ?? t("entityRecord.cert.noBrn")}</span>
        {holder && <Chip tone="neutral">{holder.current?.name}</Chip>}
        {status && <Chip tone={status.tone}>{status.label}</Chip>}
        <SuspendedSince c={c} />
        <span className="grow" />
        {open && (
          <Button variant="ghost" onClick={() => setStatusing(true)} aria-label={t(suspended ? "entityOps.resume.of" : "entityOps.suspend.of", { name: r.brn?.display ?? "" })}>
            {t(suspended ? "entityOps.resume.action" : "entityOps.suspend.action")}
          </Button>
        )}
        {verbs && onOriginal && <Button variant="ghost" onClick={onOriginal}><Eye size={16} aria-hidden /> {t("entityRecord.cert.original")}</Button>}
        {/* certificate reissue: where the certificate is shown, the way to record its newer issue (owner 2026-10-14). */}
        {open && (
          <Button variant="ghost" onClick={() => act.reissue(r.id)} aria-label={t("entityReissue.actionOf", { brn: r.brn?.display ?? "" })}><FilePlus2 size={16} aria-hidden /> {t("entityReissue.action")}</Button>
        )}
        {open && (
          <MenuButton
            buttonRef={voidTrigger}
            label={t("uiRecordActions.more", { field: `${title} ${r.brn?.display ?? r.id}` })}
            icon={<MoreHorizontal size={16} aria-hidden />}
            caret={false}
            items={[{
              id: "void",
              text: t("uiRecordActions.end.delete"),
              label: t("uiRecordActions.end.delete"),
              why: operating ? t("entity.regVoid.operatingWhy") : undefined,
            }]}
            onAction={(k) => { if (k === "void") setVoiding(true); }}
          />
        )}
      </div>
      <div className={s.facts}>
        <FactRow label={t("entityRecord.field.taxType")} action={fix(f.taxType)}>{[e.biz_kind && label(BIZ_KIND, e.biz_kind), c?.tax_type && label(TAX_TYPE, c.tax_type)].filter(Boolean).join(" · ") || none}<Planned plan={plan} fact="taxType" /></FactRow>
        <FactRow label={t("entity.name.classificationReason")} action={fix(f.classificationReason)}>{c?.classification_reason || none}<Planned plan={plan} fact="classificationReason" /></FactRow>
        <FactRow label={t("entityRecord.field.brn")} action={r.brn ? idAction("brn") : fix(f.brn)}>
          <span className="code">{r.brn?.display ?? none}</span>
        </FactRow>
        <FactRow no={1} label={name.label} wide action={fix(name)}>{name.current}{e.biz_kind === "INDIVIDUAL" ? <Planned plan={plan} fact="tradeName" /> : <Planned plan={company} fact="name" />}</FactRow>
        <FactRow no={2} label={t(corp ? "entityRecord.field.representatives" : "entityRecord.field.owner")} action={fix(ef.representatives)}>{reps ? reps.join(", ") || none : t("entity.field.restricted")}<Planned plan={company} fact="representatives" /></FactRow>
        <FactRow no={3} label={t("entityRecord.field.openedOn")} action={{ verb: f.openedOn.empty ? "enter" : "correct", onPress: () => act.field(f.openedOn) }}><span className="num">{c?.opened_on ? fmtDate(c.opened_on) : none}</span><Planned plan={plan} fact="openedOn" /></FactRow>
        {corp ? (
          <FactRow no={4} label={t("entityRecord.field.crn")} action={idAction("crn")}><span className="code">{e.crn?.display ?? none}</span></FactRow>
        ) : (
          <FactRow no={4} label={t("entityRecord.field.birthDate")}><Muted>{t("entityRecord.field.notCollected")}</Muted></FactRow>
        )}
        <FactRow no={5} label={t("entityRecord.field.businessAddress")} action={fix(f.businessAddress)}>{addressLine(c?.business_address) || none}<Planned plan={plan} fact="businessAddress" /></FactRow>
        {corp && (
          <FactRow no={6} label={t("entityRecord.field.headOffice")} action={fix(ef.headOffice)}>
            {addressLine(e.current?.head_office_address) || none}
            {samePlace(e.current?.head_office_address, c?.business_address) && <span className={s.sub}> {t("entityRecord.cert.same5")}</span>}
            <Planned plan={company} fact="headOffice" />
          </FactRow>
        )}
        <FactRow no={corp ? 7 : 6} label={t("entityRecord.field.businessTypes")} wide action={fix(f.businessTypes)}>
          {(c?.business_types ?? []).map((b, i) => (
            <span key={i} className={s.typeLine}>
              <Chip tone="neutral">{t(b.is_main ? "entityCreate.business.main" : "entityCreate.business.sub")}</Chip>
              {t("entityRecord.cert.typeLine", { sector: b.sector_as_printed || none, item: b.item_as_printed || none })}
              {b.ksic && <span className={s.sub}>{t("entityRecord.cert.ksic", { code: b.ksic.code, label: b.ksic.label })}</span>}
            </span>
          ))}
          {(c?.business_types ?? []).length === 0 && none}
          <Planned plan={plan} fact="businessTypes" />
        </FactRow>
        <FactRow no={corp ? 8 : 7} label={t("entityRecord.field.issueReason")}>{c?.issue_reason_kind ? label(ISSUE_REASON, c.issue_reason_kind as never) : none}<Planned plan={plan} fact="issueReason" /></FactRow>
        <FactRow no={9} label={t("entityRecord.field.liquor")} action={fix(f.liquor)}>{c?.liquor_license_no || none}<Planned plan={plan} fact="liquor" /></FactRow>
        <FactRow no={10} label={t("entityRecord.field.unitTaxation")} action={fix(f.unitTaxation)}>{c?.unit_taxation == null ? none : t(c.unit_taxation ? "entityRecord.cert.unitYes" : "entityRecord.cert.unitNo")}<Planned plan={plan} fact="unitTaxation" /></FactRow>
        <FactRow no={11} label={t("entityRecord.field.email")} action={fix(f.email)}>{c?.e_invoice_email || none}<Planned plan={plan} fact="email" /></FactRow>
        <FactRow label={t("entityRecord.field.issued")} action={fix(f.issued)}>{f.issued.current}<Planned plan={plan} fact="issued" /></FactRow>
        {rowless(plan).length > 0 && <FactRow label={t("entityRecord.history.scheduledWhat")}><PlannedRest plan={plan} /></FactRow>}
      </div>
      <PlannedOutcome plan={plan} />
      {showCheck && <NtsCheck flat={flat} historical={lock === "asof"} registration={r} entity={e} canManage={e.can_manage && !locked} held={lock === "loading"} onAttach={() => act.attach(r.id)} />}
      {statusing && <RegistrationStatusSheet e={e} r={r} onClose={() => setStatusing(false)} />}
      {voiding && <VoidRegistration r={r} entityId={e.id} onClose={() => { setVoiding(false); requestAnimationFrame(() => voidTrigger.current?.focus()); }} />}
    </section>
  );
}

/**
 * No certificate recorded yet: a to-do with its way in. A workplace that files under none takes its own here (org-03);
 * with no workplace yet, the first workplace carries it.
 */
export function NoCertificate({ e, flat }: { e: LegalEntity; flat?: boolean }) {
  const [attaching, setAttaching] = useState(false);
  const first = unattached([e])[0]?.w;
  const open = !useRecordLock();
  return (
    <section className={flat ? undefined : "card"} aria-labelledby="nocert-title">
      <div className={s.cardHead}><h2 id="nocert-title" className={s.cardTitle}>{t("entityRecord.cert.title")}</h2><Chip tone="warn">{t("entityRecord.cert.missing")}</Chip></div>
      <div className={s.cardBody}>
        <p className="muted">{t("entityRecord.cert.missingWhy")}</p>
        {open && first && (
          <Button variant="primary" onClick={() => setAttaching(true)} aria-label={t("entityOps.attach.actionOf", { name: first.current?.name ?? "" })}>
            <Plus size={16} aria-hidden /> {t("entityOps.attach.actionOf", { name: first.current?.name ?? "" })}
          </Button>
        )}
        {open && !first && <Link to="/org/entities/$id/workplaces/new" params={{ id: e.id }} className={buttonClass("primary")}><Plus size={16} aria-hidden /> {t("entityRecord.cert.missingAction")}</Link>}
        {open && attaching && first && <AttachHost entityId={e.id} workplaceId={first.id} onClose={() => setAttaching(false)} />}
      </div>
    </section>
  );
}
