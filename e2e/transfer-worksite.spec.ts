// SPDX-License-Identifier: LicenseRef-Proprietary
// A recorded place of work changes from a day on by a transfer that names it, the department left as it is: the history
// says the place before and after, and taking the transfer back puts the earlier place back. Synthetic data.
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible } from "./a11y";
import { registerEmployee } from "./flows";
import { reasonChip } from "./helpers/lifecycle";
import { hrAct, openCard, openHistory } from "./record";
import { staffedTenant } from "./setup-flows";
import { reasonBox, sheet, todayPreset } from "./sheet";

test.beforeAll(() => loadCatalog("ko"));

test("a transfer that names only the place of work", { tag: ["@hr"] }, async ({ browser }) => {
  const name = "Casey Field";
  const { admin } = await staffedTenant(browser, "wsite", "Work Site Co");
  await registerEmployee(admin, { name, number: "WS-0001" });
  await openHistory(admin);
  const action = t("composer.action.TRANSFER");
  const commit = (verb: "apply" | "revoke") =>
    t("composer.commit.count", { action, count: 1, unit: t("composer.unit.people"), verb: t(`composer.verb.${verb}`) });
  const transfer = sheet(admin, `${name} ${action}`);
  const history = admin.getByRole("region", { name: t("empCard.tab.events") });
  const said = (text: string) => expect(admin.getByRole("status").filter({ hasText: text })).toBeVisible();
  const move = async (to: string, address: string) => {
    await hrAct(admin, action);
    // The address is asked once the place is named.
    for (const [field, value] of [["worksite_name", to], ["worksite_address", address]] as const)
      await transfer.getByRole("textbox", { name: new RegExp(`^${t(`import.target.${field}`)}\\s*${t("uiField.optional")}`) }).fill(value);
    await todayPreset(transfer).click();
    await reasonChip(transfer, t("reason.lifecycle_transfer.BUSINESS_NEED")).click();
    await reasonBox(transfer).fill(`Starts at ${to}`);
  };
  const apply = async (to: string) => {
    await transfer.getByRole("button", { name: commit("apply"), exact: true }).click();
    await said(t("lifecycle.receipt.TRANSFER", { name, unit: to }));
  };
  const recorded = async (place: string) => {
    await openCard(admin);
    await expect(admin.getByRole("region", { name: t("empCard.sec.job") })).toContainText(place);
    await openHistory(admin);
  };

  await move("Site North", "1 Harbour Road");
  await apply("Site North");
  await recorded("Site North");

  await move("Site South", "9 Hill Road");
  const places = { name, from: "Site North", to: "Site South" };
  await expect(transfer).toContainText(t("lifecycle.consequence.TRANSFER.today", places));
  await expect(transfer.getByRole("row", { name: t("import.target.worksite_address") })).toContainText("1 Harbour Road");
  await expectAccessible(admin, "a transfer that names a place of work");
  await apply("Site South");
  const moved = history.getByRole("listitem").filter({ hasText: t("people.event.TRANSFER", { actor: "", ...places }) });
  await recorded("Site South");

  await moved.getByRole("button", { name: t("composer.verb.revoke"), exact: true }).click();
  const back = sheet(admin, t("lifecycle.rescind.title", { action }));
  await reasonChip(back, t("reason.lifecycle_cancel.PLAN_WITHDRAWN"), t("lifecycle.rescind.reason")).click();
  await back.getByRole("button", { name: commit("revoke"), exact: true }).click();
  await said(t("lifecycle.receipt.rescinded", { name, action }));
  await recorded("Site North");
});
