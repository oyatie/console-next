// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { grantAccess } from "./access-flows";
import { soloTenant } from "./chaos";
import { firstSignIn, go, kstDate } from "./flows";
import { apiOf, bearerOf, stepUpAssertion } from "./helpers/api";

test.beforeAll(() => loadCatalog("ko"));

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const posted = (page: Page, path: string) => page.waitForResponse(response =>
  response.request().method() === "POST" && new URL(response.url()).pathname === "/api/v1/policy/" + path);

test("a second administrator compares and approves a policy without changing live access", async ({ browser }) => {
  const operator = await soloTenant(browser, "policyteam", "Policy team");
  const token = bearerOf(operator);
  await go(operator, "/access/policies");
  await expect.poll(token).not.toBe("");
  const setup = apiOf(operator, token);
  // A review compares people, not accounts, so each administrator's account is linked to a personnel record.
  const administrator = async (name: string) => {
    const registered = await setup("/employees", "POST", { name, hire_date: kstDate(), idempotency_key: crypto.randomUUID() });
    expect(registered.status(), await registered.text()).toBe(201);
    const { employee } = await registered.json() as components["schemas"]["EmployeeDetail"];
    const created = await setup("/users", "POST", { display_name: name, employee_id: employee.id }, { "Idempotency-Key": crypto.randomUUID() });
    expect(created.status(), await created.text()).toBe(201);
    const account = await created.json() as components["schemas"]["UserSummary"];
    const issued = await setup("/auth/admin/otp/issue", "POST", { user_id: account.id, step_up: await stepUpAssertion(operator, setup) });
    expect(issued.status(), await issued.text()).toBe(200);
    const { otp } = await issued.json() as components["schemas"]["AdminIssueOtpResponse"];
    await grantAccess(operator, name, "full");
    return firstSignIn(browser, otp);
  };
  const author = await administrator("Policy author");
  const reviewer = await administrator("Policy reviewer");
  const api = apiOf(reviewer, bearerOf(reviewer));
  await go(author, "/access/policies");
  await button(author, t("accessPolicies.newDraft")).click();
  const dialog = author.getByRole("dialog", { name: t("accessPolicies.newDraft") });
  await dialog.getByLabel(t("accessPolicies.form.draftKey")).fill("review.work_orders");
  await dialog.getByLabel(t("accessPolicies.form.title")).fill("Work orders for dispatch");
  await dialog.getByLabel(t("accessPolicies.form.resourceType")).fill("work_order");
  await dialog.getByRole("button", { name: t("accessPolicies.condition.add") }).click();
  await dialog.getByRole("combobox", { name: t("accessPolicies.condition.number", { n: 1 }) }).selectOption("roles");
  await dialog.getByLabel(t("accessPolicies.condition.value")).fill("dispatch");
  const created = posted(author, "drafts");
  await dialog.getByRole("button", { name: t("accessPolicies.form.create") }).click();
  const response = await created;
  expect(response.status()).toBe(201);
  const draft = await response.json() as { id: string };
  const path = "/access/policies/" + draft.id;
  await expect(author).toHaveURL(url => url.pathname === path);
  const validate = posted(author, "drafts/" + draft.id + "/validate");
  await button(author, t("accessPolicies.draft.validate")).click();
  expect((await validate).ok()).toBe(true);
  const submitted = posted(author, "drafts/" + draft.id + "/submit");
  await button(author, t("accessPolicies.draft.submit")).click();
  expect((await submitted).ok()).toBe(true);
  await expect(author.getByText(t("accessPolicies.draft.selfReviewBlocked"))).toBeVisible();
  await expect(button(author, t("accessPolicies.draft.approve"))).toBeDisabled();
  await expect(button(author, t("accessPolicies.draft.reject"))).toBeDisabled();

  await go(reviewer, path);
  await reviewer.getByLabel(t("accessPolicies.sim.subjectUser")).fill("dispatcher");
  await reviewer.getByLabel(t("accessPolicies.sim.resourceId")).fill("order-1");
  const roles = reviewer.getByLabel(t("accessPolicies.sim.roles"));
  const simulate = button(reviewer, t("accessPolicies.draft.simulate"));
  await roles.fill("dispatch");
  const comparison = posted(reviewer, "simulate");
  await simulate.click();
  const paired = await comparison;
  expect(paired.ok()).toBe(true);
  expect(await paired.json()).toMatchObject({ current_outcome: { effect: "deny" }, outcome: { effect: "allow" } });
  const allowed = reviewer.getByText(t("accessPolicies.sim.result", { effect: t("accessCheck.effect.allow") }));
  await expect(allowed).toBeVisible();
  await roles.fill("observer");
  await expect(allowed).toHaveCount(0);
  await simulate.click();
  await expect(reviewer.getByText(t("accessPolicies.sim.result", { effect: t("accessCheck.effect.deny") }))).toHaveCount(2);

  const review = posted(reviewer, "drafts/" + draft.id + "/review");
  const approve = t("accessPolicies.draft.approve");
  await reviewer.getByLabel(t("accessPolicies.draft.reviewNote")).fill("Reviewed both dispatch and observer.");
  await button(reviewer, approve).click();
  const confirmation = reviewer.getByRole("dialog", { name: t("accessPolicies.draft.confirmApproveTitle") });
  // The lifecycle release toggle adds a confirmation before sending the same command.
  if (await Promise.race([review.then(() => false), confirmation.waitFor().then(() => true)])) {
    await confirmation.getByRole("button", { name: approve }).click();
  }
  expect((await review).ok()).toBe(true);
  const decided = await api("/policy/drafts/" + draft.id);
  expect(await decided.json()).toMatchObject({ review_status: "approved_for_promotion" });
  const { org_id: org } = await (await api("/me/authz")).json();
  const request = {
    subject: { user_id: "dispatcher", org, roles: ["dispatch"], clearance_keys: [] },
    action: "view",
    resource: { org, resource_type: "work_order", resource_id: "order-1" },
  };
  const live = await api("/policy/authorize", "POST", { request });
  expect(live.ok()).toBe(true);
  expect(await live.json()).toMatchObject({ outcome: { effect: "deny" } });
});
