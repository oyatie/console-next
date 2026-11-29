// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { screens } from "../states/registry";
import { AT, authz, id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";

type Poll = components["schemas"]["PollResponse"];
const path = "/api/v1/collaboration/polls";
const ballot: Poll = { id: id(861), question: "Choose a shift", title: "Shift selection", status: "OPEN", target_scope_type: "TENANT",
  anonymity: "ANONYMOUS", allow_multiple: false, options: [{ id: id(862), label: "Morning", position: 0, vote_count: 0 },
    { id: id(863), label: "Evening", position: 1, vote_count: 0 }], vote_count: 0, my_vote: { submitted: false },
  created_at: AT, updated_at: AT, created_by: authz.user_id, policy: { enforcement: "server", scope_type: "TENANT", visibility: "org_members" } };

async function mount(page: Page, manager: boolean) {
  const screen = await mockScreen(page, screens[0], "empty");
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: ["served_polls", ...(manager ? ["notice_manage"] : [])].map((feature): components["schemas"]["MeAuthzCapability"] => ({
    feature, permission: "allow", org_wide: true, scoped: false, branch_scope: { kind: "all" },
  })) } });
  return screen;
}

test("draft, open and close a ballot from the polls register", async ({ page }) => {
  const screen = await mount(page, true);
  let stored: Poll | undefined;
  await mockRoute(page, "get", path, req => ({ status: 200, json: { items: stored && stored.status === new URL(req.url()).searchParams.get("status") ? [stored] : [], next_offset: null } }));
  await mockRoute(page, "post", path, req => {
    const body = req.postDataJSON();
    expect(body).toMatchObject({ status: "DRAFT", target_scope_type: "TENANT", options: ["Morning", "Evening"] });
    expect(req.headers()["idempotency-key"]).toBeTruthy();
    stored = { ...ballot, status: "DRAFT" }; return { status: 200, json: stored };
  });
  await mockRoute(page, "post", "/api/v1/collaboration/polls/{id}/status", req => {
    expect(req.postDataJSON().expected_updated_at).toBe(stored!.updated_at);
    stored = { ...stored!, status: req.postDataJSON().status, updated_at: "2026-10-27T09:00:00Z" };
    return { status: 200, json: stored };
  });
  try {
    await page.goto("/");
    await page.getByRole("link", { name: t("polls.title"), exact: true }).first().click();
    await page.getByRole("button", { name: t("polls.create") }).click();
    const dialog = page.getByRole("dialog");
    await dialog.getByRole("textbox", { name: t("polls.subject") }).fill(ballot.title);
    await dialog.getByRole("textbox", { name: t("polls.question") }).fill(ballot.question);
    await dialog.getByRole("textbox", { name: t("polls.choices") }).fill("Morning\nEvening");
    await dialog.getByRole("combobox", { name: t("internalCalendar.audience") }).selectOption("TENANT");
    await dialog.getByRole("button", { name: t("polls.draft") }).click();
    for (const action of ["polls.open", "polls.close"] as const) {
      await page.getByRole("button", { name: t(action), exact: true }).click();
      await page.getByRole("dialog").getByRole("button", { name: t("polls.confirm") }).click();
    }
    await expect(page.getByRole("button", { name: t("polls.archive") })).toBeVisible();
    await page.reload();
    await page.getByRole("combobox", { name: t("polls.status") }).selectOption("CLOSED");
    await expect(page.getByRole("row").filter({ hasText: ballot.title })).toBeVisible();
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

for (const mobile of [false, true]) test(`a member votes and sees the saved choice after reload on ${mobile ? "phone" : "desktop"}`, async ({ page }) => {
  if (mobile) await page.setViewportSize({ width: 390, height: 844 });
  const screen = await mount(page, false);
  let stored = { ...ballot }, ceremonies = 0;
  await mockRoute(page, "get", path, () => ({ status: 200, json: { items: [stored], next_offset: null } }));
  if (mobile) {
    await page.route("**/api/v1/auth/passkey/step-up/start", route => {
      expect(route.request().postDataJSON().binding).toMatchObject({ action_kind: "POLL_VOTE", object_id: ballot.id });
      ceremonies++; return route.fulfill({ json: { ceremony_id: id(864), challenge: { publicKey: { challenge: "Y2hhbGxlbmdl" } } } });
    });
    await page.addInitScript(() => { Object.defineProperty(navigator.credentials, "get", { configurable: true, value: async () => ({ toJSON: () => ({ id: "credential" }) }) }); });
  }
  await mockRoute(page, "post", mobile ? "/api/v1/mobile/collaboration/polls/{id}/vote" : "/api/v1/collaboration/polls/{id}/vote", req => {
    expect(req.postDataJSON().selected_option_ids).toEqual([id(862)]);
    if (mobile) expect(req.postDataJSON().step_up.assertion.ceremony_id).toBe(id(864));
    stored = { ...stored, my_vote: { submitted: true, selected_option_ids: [id(862)] }, vote_count: 1 };
    return { status: 200, json: stored };
  });
  try {
    await page.goto("/polls");
    await page.getByText(ballot.title, { exact: true }).first().click();
    await page.getByRole("combobox", { name: t("polls.single") }).selectOption(id(862));
    await page.getByRole("button", { name: t("polls.vote"), exact: true }).click();
    await expect(page.getByText(t("polls.voted"))).toBeVisible();
    await page.reload(); await page.getByText(ballot.title, { exact: true }).first().click();
    await expect(page.getByRole("combobox", { name: t("polls.single") })).toHaveValue(id(862));
    expect(ceremonies).toBe(mobile ? 1 : 0);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});
