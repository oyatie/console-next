// Planners for registering a legal entity from its first certificate, and a further certificate of an
// existing entity (ADR-010): the draft and the section confirmations in, the request body or the reasons it
// cannot be sent out. Pure.
import type { CreateRegistrationRequest, LegalEntityInput } from "@console/api/pending";
import { krAddress } from "../../../reference/entity/domain/address";
import { phoneE164 } from "../../../lib/pure/formats";
import { wholeOf } from "../../../ui/number-field/whole-amount";
import { missing, problems, representativeCount, type Draft, type FieldKey, type Problem, type Section } from "./draft";

// One address reader for every slice: a typed address names its district the same way everywhere.
export { krAddress };

export type Facts = {
  today: string;
  /** The uploaded certificate, if any: issue reason and date become required. */
  documentId?: string;
};
export type Refused = { ok: false; errors: Partial<Record<FieldKey, Problem>>; missing: Record<Section, number> };
/**
 * The first certificate creates the entity, then its registration (two server calls, the second retried alone
 * if it fails). `headOffice`: whether the head office is this certificate's place, gets a workplace of its own,
 * or is only an office (then withholding is filed at the entity's head office with no workplace).
 */
export type EntityCreate = { entity: LegalEntityInput; registration: CreateRegistrationRequest; headOffice: "SAME_AS_WORKPLACE" | "CREATE_WORKPLACE" | "OFFICE_ONLY" };
export type Plan = { ok: true; body: EntityCreate } | Refused;

const orNull = (s: string) => s.trim() || null;

/** Problems and gaps; the server re-validates everything. */
function check(d: Draft, f: Facts): Refused | null {
  const withDocument = Boolean(f.documentId);
  const errors = problems(d, { withDocument, showRequired: true, today: f.today });
  return Object.keys(errors).length > 0 ? { ok: false, errors, missing: missing(d, withDocument) } : null;
}

/** A further certificate of an existing entity (a new workplace's own registration). */
export function planRegistration(d: Draft, f: Facts): { ok: true; body: CreateRegistrationRequest } | Refused {
  return check(d, f) ?? { ok: true, body: registrationOf(d, f.documentId) };
}

export function planEntityCreate(d: Draft, f: Facts): Plan {
  const refused = check(d, f);
  if (refused) return refused;
  const corp = d.bizKind === "CORPORATION";
  const named = d.representatives.map((n) => n.trim()).filter(Boolean);
  const body: EntityCreate = {
    entity: {
      biz_kind: d.bizKind!,
      name: d.name.trim(),
      display_name: d.displayName.trim() || null,
      english_name: d.englishName.trim() || null,
      representatives: named,
      additional_representatives: 0,
      // One representative is a fact, not a choice; more than one was asked.
      representation_mode: representativeCount(d) > 1 ? d.representationMode! : "SINGLE",
      crn: corp ? d.crn : null,
      incorporated_on: d.incorporatedOn || null,
      fiscal_year_end_month: d.fiscalYearEndMonth,
      capital_won: wholeOf(d.capitalWon),
      directors: [],
      main_phone: d.mainPhone ? phoneE164(d.mainPhone) : null,
      main_ksic: d.mainKsic,
      // A corporation's head office is required: this certificate's place, or the one given.
      head_office_address: !corp ? null : krAddress(d.headOffice === "OTHER" ? d.headOfficeAddress! : d.businessAddress!),
    },
    registration: registrationOf(d, f.documentId),
    headOffice: !corp || d.headOffice === "SAME" ? "SAME_AS_WORKPLACE" : d.headOfficeWorkplace!,
  };
  return { ok: true, body };
}

/** The registration as typed; `documentId`: the kept certificate it is typed from, attached as its evidence. */
function registrationOf(d: Draft, documentId?: string): CreateRegistrationRequest {
  return {
    ...(documentId ? { document_id: documentId } : {}),
    ...(d.bizKind === "INDIVIDUAL" ? { trade_name: d.name.trim() } : {}),
    brn: d.brnPendingReason ? null : d.brn,
    brn_pending_reason: d.brnPendingReason ?? null,
    opened_on: d.openedOn,
    business_address: krAddress(d.businessAddress!),
    business_types: d.businessTypes.map((b, i) => ({ is_main: i === 0, sector: b.sector.trim(), item: b.item.trim(), nts_code: b.ntsCode, ksic: b.ksic })),
    production_factor: orNull(d.productionFactor),
    issue_reason_kind: d.issueReason,
    issue_reason_sub: d.issueReason === "CORRECTION" ? d.correction : null,
    issue_reason_as_printed: d.issueReason === "OTHER_AS_PRINTED" ? orNull(d.issueReasonPrinted) : null,
    co_owners: d.bizKind === "INDIVIDUAL" ? d.coOwners.map((n) => n.trim()).filter(Boolean) : [],
    liquor_license_no: orNull(d.liquorLicenseNo),
    unit_taxation: d.unitTaxation!,
    e_invoice_email: orNull(d.eInvoiceEmail),
    cert_issued_on: d.certIssuedOn || null,
    tax_office_code: d.taxOfficeCode,
    tax_office_label: d.taxOfficePrinted.trim(),
    tax_type: d.taxType!,
  };
}
