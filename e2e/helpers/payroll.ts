// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Page } from "@playwright/test";
import { t } from "@console/i18n";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { go } from "../flows";

/**
 * Fills Console's inline pay group setup (/payroll/setup draws it on the page, not in a sheet) for `entity` (its id
 * or its name): paid on the wage month's last day, both periods from the 1st of that month, monthly pay only. The usual
 * rules stay as the form fills them (the business day before a holiday, calendar-day proration, not sensitive). Nothing
 * is saved: the caller presses `save`. Needs the ko catalog loaded.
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
  await setup.getByRole("group", { name: t("payroll.variablePeriod"), exact: false }).getByLabel(t("payroll.setup.month"), { exact: false }).selectOption("0");
  await setup.getByRole("checkbox", { name: t("payroll.rule.HOURLY"), exact: true }).press("Space");
  return { setup, name: nameBox, save: setup.getByRole("button", { name: commitLabel({ kind: "payGroup", mode: "save" }), exact: true }) };
}
