import { useState } from "react";
import { t } from "@console/i18n";
import type { CreateWorkplaceRequest, LegalEntity } from "@console/api/pending";
import { addRegistration, createWorkplace, readVersion, reviseEntity, stepKey } from "../api";
import { krAddress, planRegistration } from "../domain/plan";
import { entityPlace } from "../domain/record-values";
import { entityInput, headOfficeSettled, samePlace, unheld, unitRegistration } from "../domain/view";
import { asksOf, emptyWorkplace, INSURERS, planWorkplace, workplaceProblems, type RegMode, type WorkplaceDraft } from "../domain/workplace";
import { useEntityDraft } from "./use-entity-draft";
import { useCommand } from "../../../lib/react/command";
import { STRUCTURE_READS } from "../../../reference/org/api";
import { LocalRefusal } from "../../../lib/refusal";
import { todayKst } from "../../../lib/pure/today";

/** The social insurance answer: one of the server's shortcuts, or "reported with another workplace's numbers" (PART_OF). */
export type InsuranceAnswer = WorkplaceDraft["insurance"] | "JOINT";
export type VatUnit = "PER_WORKPLACE" | "CONSOLIDATED_PAYMENT";

/**
 * The workplace add sheet's state and save (S5-create). Nothing is preselected: kind, withholding and social insurance are answered
 * (D7); business registration may stay unanswered (linked later). During setup any of them, the address and the opening date may
 * stay unanswered and are saved as not entered, with everything that was answered; after go-live they are asked. A further
 * workplace's opening date starts from today shown in the field; the first one stood there before today, so its date is asked.
 */
export function useWorkplaceCreate(e: LegalEntity, opts: { kinds: boolean; setup?: boolean; onSaved: (id: string, another: boolean) => void }) {
  const corp = e.biz_kind === "CORPORATION";
  const free = unheld(e);
  const unit = unitRegistration(e);
  const fresh = (): WorkplaceDraft => (opts.setup ? emptyWorkplace() : { ...emptyWorkplace(), openedOn: todayKst() });
  // The first workplace is mostly where, and as old as, the legal entity itself: it starts from what was entered there.
  const first = (): WorkplaceDraft => {
    const draft = fresh();
    const { address, openedOn } = entityPlace(e);
    return { ...draft, address: draft.address ?? address, openedOn };
  };
  const [w, setW] = useState<WorkplaceDraft>(() => (e.workplaces.length ? fresh() : first()));
  const [kind, setKind] = useState<string | null>(null);
  const [ins, setIns] = useState<InsuranceAnswer>(null);
  const [joint, setJoint] = useState<string | null>(null);
  const [vat, setVat] = useState<VatUnit | null>(null);
  const [addedReg, setAddedReg] = useState<string | null>(null);
  const reg = useEntityDraft({ scope: "registration", bizKind: e.biz_kind ?? null });
  const set = <K extends keyof WorkplaceDraft>(k: K, v: WorkplaceDraft[K]) => setW((x) => ({ ...x, [k]: v }));

  const mode: RegMode = w.regMode ?? "LATER";
  const chosen = free.find((r) => r.id === (free.length === 1 ? free[0]!.id : w.registrationId));
  const lacks = { address: Boolean(chosen && !chosen.current?.business_address), openedOn: Boolean(chosen && !chosen.current?.opened_on) };
  const asks = asksOf({ regMode: mode, isAbstract: w.isAbstract }, lacks);
  const place = mode === "EXISTING" && !asks.address ? chosen?.current?.business_address : mode === "NEW" && reg.draft.businessAddress ? krAddress(reg.draft.businessAddress) : mode === "NOT_REQUIRED" && w.isAbstract ? null : w.address ? krAddress(w.address) : null;
  const evident = corp && samePlace(place, e.current?.head_office_address);
  const askHeadOffice = !headOfficeSettled(e) && !evident;
  const askVat = mode === "NEW" && e.current?.vat_unit_mode_basis !== "DECLARED" && reg.draft.unitTaxation === false && e.registrations.some((r) => !r.closed_on);
  const draft: WorkplaceDraft = { ...w, regMode: mode, registrationId: chosen?.id ?? null, insurance: ins === "JOINT" ? "ALL_ESTABLISHED_NUMBERS_LATER" : ins };
  // Only what the server needs is required: in setup the opening date may wait (recorded as not entered); a workplace with no certificate needs its address.
  const problems = Object.fromEntries(Object.entries(workplaceProblems(draft, { askHeadOffice, showRequired: true, lacks })).filter(([k]) => !(opts.setup && k === "openedOn")));
  const regOk = mode !== "NEW" || planRegistration(reg.draft, { today: reg.today, documentId: reg.doc?.id }).ok;
  const missing = {
    name: !w.name.trim(),
    kind: opts.kinds && kind === null,
    withholding: w.independentAccounts === null,
    insurance: ins === null || (ins === "JOINT" && joint === null),
  };
  const complete = !Object.values(missing).some(Boolean) && Object.keys(problems).length === 0 && regOk && (!askVat || vat !== null);
  // In setup what is unanswered may wait and is saved as not entered: the kind, where withholding is filed, the head
  // office, the social insurance answer, the address and the opening date. A value typed wrong, or an answer begun and
  // left unfinished (a certificate, a chosen insurance's numbers), holds the save in place in every phase.
  const notEntered = {
    kind: missing.kind,
    withholding: missing.withholding,
    headOffice: problems.headOffice === "required",
    insurance: ins === null,
    address: problems.address === "required",
    openedOn: Boolean(opts.setup) && asks.openedOn && !w.openedOn,
  };
  const waits = (k: string, p: unknown) => p === "required" && (k === "independentAccounts" || k in notEntered) && (k !== "insurance" || ins === null);
  const holds = Object.entries(problems).some(([k, p]) => !waits(k, p)) || (ins === "JOINT" && joint === null) || !regOk || (askVat && vat === null);
  const partial = Boolean(opts.setup) && !complete && !missing.name && !holds;
  // Nothing beyond the name and opening date: drafted by its name, as the roster import drafts one.
  const named = partial && mode === "LATER" && !w.address && !kind && w.independentAccounts === null && w.headOffice === null && ins === null && !w.phone && !w.email;
  const ready = complete || partial;

  const headOffice = headOfficeSettled(e) ? false : evident ? true : w.headOffice;
  const body = (registrationId: string | null, openedOn?: string): CreateWorkplaceRequest & { kind_code?: string | null } => {
    const { insurance: planned, ...plan } = planWorkplace(draft, { corp, registrationId, openedOn, headOffice, lacks });
    // An insurance answer not given is left out: during setup the server records the workplace without one.
    const insurance: CreateWorkplaceRequest["insurance"] | undefined =
      ins === "JOINT" ? { shortcut: "PER_INSURER", insurers: INSURERS.map((insurer) => partOf(insurer)) } : ins === null ? undefined : planned;
    return { ...plan, ...(insurance ? { insurance } : {}), ...(opts.kinds ? { kind_code: kind } : {}) };
  };
  // Reported under the main workplace's relation: its status and number, marked PART_OF (never the BRN, D11).
  const partOf = (insurer: (typeof INSURERS)[number]) => {
    const r = e.workplaces.find((x) => x.id === joint)?.insurance.find((i) => i.insurer === insurer);
    const status = r && r.status !== "ENDED" ? r.status : "NOT_ESTABLISHED";
    const own = status === "ESTABLISHED";
    return { insurer, status, unit_mode: "PART_OF" as const, main_workplace_id: joint, mgmt_no: own ? (r?.mgmt_no?.value ?? null) : null, established_on: own ? (r?.established_on ?? null) : null };
  };
  const save = useCommand({
    run: async (another: boolean, key: string) => {
      // A blank opening date is left out, so the server knows nobody entered it.
      if (named) return { id: (await createWorkplace(stepKey(key, 2), e.id, { name: w.name.trim(), ...(w.openedOn ? { opened_on: w.openedOn } : {}) })).record.id, another };
      let registrationId = mode === "EXISTING" ? (chosen?.id ?? null) : mode === "UNIT_TAXATION_SUB" ? (unit?.id ?? null) : null;
      let openedOn = chosen?.current?.opened_on ?? undefined;
      if (mode === "NEW") {
        const r = planRegistration(reg.draft, { today: reg.today, documentId: reg.doc?.id });
        if (!r.ok) throw new Error("unreachable: planned before submit");
        if (askVat && !addedReg) {
          const base = entityInput(e);
          if (!base) throw new LocalRefusal(t("workplace.vat.restricted"));
          await reviseEntity(stepKey(key, 0), e.id, { ...base, vat_unit_mode: vat, effective_from: reg.today, reason_code: "VAT_UNIT_DECLARED", expected_version: readVersion(e) });
        }
        registrationId = addedReg ?? (await addRegistration(stepKey(key, 1), e.id, r.body)).record.id;
        setAddedReg(registrationId);
        openedOn = r.body.opened_on;
      }
      const saved = await createWorkplace(stepKey(key, 2), e.id, body(registrationId, openedOn));
      return { id: saved.record.id, another };
    },
    invalidates: STRUCTURE_READS,
    announce: () => t("workplace.new.saved", { name: w.name.trim() }),
    onSuccess: (out) => {
      if (out.another) {
        setW(fresh());
        setKind(null);
        setIns(null);
        setJoint(null);
        setAddedReg(null);
      }
      opts.onSaved(out.id, out.another);
    },
  });
  return { w, set, asks, kind, setKind, ins, setIns, joint, setJoint, vat, setVat, reg, mode, free, unit, chosen, corp, askHeadOffice, askVat, evident, problems, missing, complete, notEntered, named, ready, save, today: reg.today };
}
export type WorkplaceCreate = ReturnType<typeof useWorkplaceCreate>;
