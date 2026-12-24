// SPDX-License-Identifier: LicenseRef-Proprietary
// What registering a person says: the place, a refusal, a warning and a number that was not recorded. Kept apart from the
// history's words, which the registration forms never load.
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtKrw } from "@console/i18n/format";
import { ID_TYPE, label } from "../../../lib/labels";
import { outcomeUnknown } from "../../../lib/react/command";
import { failureText, signInError } from "../../../lib/refusal";
import { entityNameText } from "../../../reference/entity/present";
import { unitPath } from "../../../reference/org/present";
import { problemOf } from "../api";
import type { PlaceOption } from "../domain/register-place";

export const placeEntityText = (o: PlaceOption) => o.entityRecord ? entityNameText(o.entityRecord) : t("entity.name.unconfirmed");
export const placeText = (units: components["schemas"]["OrgUnitHead"][], o: PlaceOption) => [placeEntityText(o), unitPath(units, o.unit)].join(t("uiChoice.pathSeparator"));

/** the people catalog's words for a refusal code (each names the way forward), if it has them. */
export const peopleRefusal = (code: string) => (isMessageId(`exit.error.${code}`) ? t(`exit.error.${code}` as never) : isMessageId(`people.refusal.${code}`) ? t(`people.refusal.${code}` as never) : undefined);

export function employeeWarningText(w: components["schemas"]["EmployeeCreateWarning"]) {
  return w.code === "pay_below_minimum_wage"
    ? `${t("people.warning.pay.title")} · ${t("people.warning.pay.body", { floor: fmtKrw(w.floor_won?.toString()) })}`
    : `${t("people.sameName.chip")} · ${t(w.code === "same_name_same_hire_date" ? "people.sameName.sameHireDate" : "people.sameName.reason")}`;
}

/**
 * A number typed with a registration that was not recorded: by its kind, why, and that the card records it. A lost
 * answer may have recorded it, so that only asks to check.
 */
export function missedNumberText({ kind, error }: { kind: (typeof ID_TYPE.values)[number]; error: unknown }) {
  const name = label(ID_TYPE, kind);
  if (outcomeUnknown(error)) return t("register.rrn.unknown", { kind: name });
  // Another person holding the number, right after a registration, is most likely this person registered twice.
  const own = (code: string) => (code === "rrn_in_use" ? t("register.rrn.inUse") : isMessageId(`empCard.rrn.error.${code}`) ? t(`empCard.rrn.error.${code}` as never) : undefined);
  const reason = problemOf(error) ? failureText(error, own) : signInError(error) ?? t("register.rrn.cancelled");
  return t("register.rrn.missed", { kind: name, reason });
}
