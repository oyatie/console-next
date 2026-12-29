// SPDX-License-Identifier: LicenseRef-Proprietary
// What the rows of a company or a certificate read of one of its states, so a planned state is told in the words of
// the one that stands.
import type { BusinessRegistration, LegalEntity } from "@console/api/pending";
import { t } from "@console/i18n";
import { ISSUE_REASON, label, labeled, RECORD_STATUS, REPRESENTATION } from "../../../lib/labels";
import type { EntityState, RegistrationState } from "../domain/planned";
import { entityFields } from "./record-entity-fields";
import { registrationFields } from "./record-registration-fields";
import type { Shown } from "./use-planned";

const none = () => t("entityOps.info.none");
const fields = (specs: Record<string, { label: string; current: string }>, unseen: readonly string[]): Shown =>
  Object.fromEntries(Object.entries(specs).map(([k, f]) => [k, { label: f.label, value: f.current, row: !unseen.includes(k) }]));

export function entityFacts(e: LegalEntity, state: EntityState): Shown {
  const mode = state.vat_unit_mode;
  return {
    // The certificate prints these two; without one the page has no row for them.
    ...fields(entityFields({ ...e, current: state }), e.registrations.length > 0 ? [] : ["representatives", "headOffice"]),
    representationMode: { label: t("entityRecord.field.representationMode"), value: state.representation_mode ? label(REPRESENTATION, state.representation_mode) : none() },
    vatUnit: { label: t("entityRecord.vat.unit"), value: mode ? t(`entity.vat.${mode}`) : none(), given: state.vat_unit_mode_basis !== "DECLARED" },
  };
}

export function registrationFacts(e: LegalEntity, r: BusinessRegistration, state: RegistrationState): Shown {
  return {
    ...fields(registrationFields({ ...r, current: state }), e.biz_kind === "INDIVIDUAL" ? ["coOwners"] : ["coOwners", "tradeName"]),
    issueReason: { label: t("entityRecord.field.issueReason"), value: state.issue_reason_kind ? label(ISSUE_REASON, state.issue_reason_kind as never) : none() },
    status: { label: t("workplace.field.status"), value: labeled(RECORD_STATUS, state.status).label, row: false },
  };
}
