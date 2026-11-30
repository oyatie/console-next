// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Page } from "@playwright/test";
import { t } from "@console/i18n";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { go } from "../flows";

/**
 * Fills Console's inline pay group setup (/payroll/setup draws it on the page, not in a sheet) for `entity` (its id
 * or its name) with every rule chosen: paid on the month's last day, the business day before a holiday, both periods
 * from the 1st of the month, calendar-day proration, attestation only, not sensitive, monthly pay. Nothing is saved:
 * the caller presses `save`. Needs the ko catalog loaded.
 */
export async function fillPayGroup(page: Page, entity: string, name: string) {
  await go(page, "/payroll/setup");
  const setup = page.getByRole("main");
  await setup.getByRole("combobox", { name: t("payroll.entity") }).selectOption(entity);
  const nameBox = setup.getByLabel(t("payroll.setup.name"), { exact: false });
  await nameBox.fill(name);
  const pay = setup.getByRole("group", { name: t("payroll.payDateRule"), exact: false });
  await pay.getByLabel(t("payroll.setup.month"), { exact: false }).selectOption("0");
  await pay.getByLabel(t("payroll.setup.day"), { exact: false }).selectOption("LAST_DAY");
  await pay.getByLabel(t("payroll.setup.holiday"), { exact: false }).selectOption("PREVIOUS");
  for (const period of ["basePeriod", "variablePeriod"] as const) {
    const group = setup.getByRole("group", { name: t(`payroll.${period}`), exact: false });
    await group.getByLabel(t("payroll.setup.month"), { exact: false }).selectOption("0");
    await group.getByLabel(t("payroll.setup.startDay"), { exact: false }).selectOption("FIRST");
  }
  await setup.getByLabel(t("payroll.proration"), { exact: false }).selectOption("CALENDAR_DAYS");
  await setup.getByLabel(t("payroll.channel"), { exact: false }).selectOption("ATTESTATION_ONLY");
  await setup.getByLabel(t("payroll.sensitive"), { exact: false }).selectOption("false");
  await setup.getByRole("checkbox", { name: t("payroll.rule.MONTHLY"), exact: true }).press("Space");
  return { setup, name: nameBox, save: setup.getByRole("button", { name: commitLabel({ kind: "payGroup", mode: "save" }), exact: true }) };
}
