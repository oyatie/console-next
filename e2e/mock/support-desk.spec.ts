// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { installFaultClock } from "../states/fault-clock";
import { screens } from "../states/registry";
import { AT, authz, failure, id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";

type S = components["schemas"];
const list = "/api/v1/support/tickets",
  detail = "/api/v1/support/tickets/{id}";
const branch = { id: id(901), branch_id: id(901), label: "Harbor branch" };
const operator = { id: id(902), branch_id: branch.id, label: "Min Kim" };
async function mount(page: Page, caps: string[]) {
  const screen = await mockScreen(page, screens[0], "empty");
  await mockRoute(page, "get", "/api/v1/me/authz", {
    status: 200,
    json: {
      ...authz,
      capabilities: caps.map((feature) => ({
        feature,
        org_wide: true,
        scoped: true,
        permission: "allow" as const,
        branch_scope: { kind: "all" as const },
      })),
    },
  });
  return screen;
}
test("a signed-in member submits a customer request and the receipt clears personal details", async ({ page }) => {
  const screen = await mount(page, ["served_support_intake"]);
  let posts = 0;
  await mockRoute(page, "post", "/api/v1/support/customer-intake", (req) => {
    const body = req.postDataJSON();
    expect(body).toEqual({
      title: "Dock alarm",
      body: "Alarm on startup",
      requester_name: "Site lead",
      requester_contact: "office@example.test",
      category: "OPERATIONAL",
      priority: "MEDIUM",
    });
    expect(req.headers()["idempotency-key"]).toBeTruthy();
    posts++;
    return { status: 202, json: { status: "received" } };
  });
  try {
    await page.goto("/support/request");
    const send = page.getByRole("button", { name: t("desk.send"), exact: true });
    await expect(send).toBeDisabled();
    for (const [label, value] of [
      ["desk.subject", "Dock alarm"],
      ["desk.body", "Alarm on startup"],
      ["desk.name", "Site lead"],
      ["desk.contact", "office@example.test"],
    ] as const) {
      await page.getByRole("textbox", { name: t(label) }).fill(value);
    }
    await send.click();
    await expect(page.getByText(t("desk.received"), { exact: true })).toBeVisible();
    await page.getByRole("button", { name: t("desk.another") }).click();
    await expect(page.getByRole("textbox", { name: t("desk.contact") })).toHaveValue("");
    await expect(page.getByRole("link", { name: t("desk.title"), exact: true })).toHaveCount(0);
    expect(posts).toBe(1);
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
test("staff create a branch request, assign an operator, record a customer response and read its history", async ({
  page,
}) => {
  const screen = await mount(page, ["served_support_desk", "served_support_intake", "served_support_comment"]);
  const row: S["SupportTicketSummary"] = {
    id: id(903),
    origin: "INTERNAL",
    category: "OPERATIONAL",
    priority: "MEDIUM",
    status: "OPEN",
    title: "Door alarm",
    requester_name: "Team lead",
    requester_user_id: operator.id,
    branch_id: branch.id,
    assignee_user_id: operator.id,
    assignee_name: null,
    due_at: null,
    created_at: AT,
    updated_at: AT,
    resolved_at: null,
    closed_at: null,
    site_id: null,
    site_name: null,
    customer_id: null,
    customer_name: null,
    work_order_id: null,
    routing: { branch_id: branch.id, requester_user_id: operator.id, assignee_user_id: null },
  };
  const record: S["SupportTicketDetail"] = {
    ticket: row,
    body: "Alarm repeats",
    branch_name: branch.label,
    requester_contact: null,
    comments: [],
    acceptances: [],
  };
  let created = false;
  await mockRoute(page, "get", list, () => ({
    status: 200,
    json: { items: created ? [row] : [], total: created ? 1 : 0, next_cursor: null },
  }));
  await mockRoute(page, "get", detail, () => ({ status: 200, json: record }));
  await mockRoute(page, "get", "/api/v1/support/options", (req) => {
    const q = new URL(req.url()).searchParams;
    const site = { id: id(908), branch_id: branch.id, label: "Orion dock" },
      order = { id: id(909), branch_id: branch.id, label: "WO-590" };
    const options =
      q.get("kind") === "branch"
        ? [branch]
        : q.get("branch_id") !== branch.id
          ? []
          : q.get("kind") === "site"
            ? [site]
            : q.get("kind") === "work_order" && q.get("site_id") === site.id
              ? [order]
              : [operator];
    return { status: 200, json: { items: options, next_offset: null } };
  });
  await mockRoute(page, "post", list, (req) => {
    expect(req.postDataJSON()).toMatchObject({ branch_id: branch.id, title: row.title, body: record.body });
    created = true;
    return { status: 201, json: row };
  });
  await mockRoute(page, "post", "/api/v1/support/tickets/{id}/assign", (req) => {
    expect(req.postDataJSON()).toEqual({ assignee_user_id: operator.id, branch_id: branch.id });
    row.assignee_name = operator.label;
    row.routing!.assignee_user_id = operator.id;
    return { status: 200, json: row };
  });
  await mockRoute(page, "post", "/api/v1/support/tickets/{id}/comments", (req) => {
    const data = req.postDataJSON();
    expect(data).toEqual({ body: "Vendor confirmed", is_internal_note: true });
    const c: S["SupportTicketComment"] = {
      ...data,
      id: id(904),
      ticket_id: row.id,
      author_user_id: operator.id,
      author_name: operator.label,
      created_at: AT,
    };
    record.comments.push(c);
    return { status: 201, json: c };
  });
  await mockRoute(page, "post", "/api/v1/support/tickets/{id}/link", (req) => {
    const data = req.postDataJSON();
    row.site_id = data.site_id;
    row.work_order_id = data.work_order_id;
    row.site_name = row.site_id ? "Orion dock" : null;
    record.work_order_no = row.work_order_id ? "WO-590" : null;
    return { status: 200, json: row };
  });
  await mockRoute(page, "post", "/api/v1/support/tickets/{id}/transition", (req) => {
    row.status = req.postDataJSON().to_status;
    return { status: 200, json: row };
  });
  await mockRoute(page, "post", "/api/v1/support/tickets/{id}/acceptance", (req) => {
    const data = req.postDataJSON();
    expect(data).toMatchObject({
      kind: "CUSTOMER_DECLINED",
      channel: "PHONE",
      accepted_by: "Jo",
      note: "Still audible",
    });
    const accepted: S["SupportTicketAcceptance"] = {
      ...data,
      id: id(905),
      ticket_id: row.id,
      occurred_at: AT,
      recorded_by_user_id: operator.id,
      recorded_by_name: operator.label,
    };
    record.acceptances!.push(accepted);
    row.status = "IN_PROGRESS";
    return { status: 201, json: accepted };
  });
  const form = page.getByRole("dialog"),
    submit = form.locator("button[type=submit]");
  const open = (kind: "create" | "assign" | "comment" | "transition" | "acceptance" | "link") =>
    page.getByRole("button", { name: t(`desk.action.${kind}`), exact: true }).click();
  const finish = async () => {
    await submit.click();
    await expect(form).toHaveCount(0);
  };
  try {
    await page.goto("/support");
    await open("create");
    await form.getByRole("combobox", { name: t("desk.option.branch") }).fill("Harbor");
    await page.getByRole("option", { name: /Harbor branch/ }).click();
    await form.getByRole("textbox", { name: t("desk.subject") }).fill(row.title);
    await form.getByRole("textbox", { name: t("desk.body") }).fill(record.body!);
    await finish();
    await expect(page.getByText(record.body!, { exact: true })).toBeVisible();
    await open("assign");
    await form.getByRole("combobox", { name: t("desk.option.assignee") }).fill("Min");
    await page.getByRole("option", { name: /Min Kim/ }).click();
    await finish();
    await open("link");
    await form.getByRole("combobox", { name: t("desk.option.site") }).fill("Orion");
    await page.getByRole("option", { name: /Orion dock/ }).click();
    await form.getByRole("combobox", { name: t("desk.option.work_order") }).fill("WO-");
    await page.getByRole("option", { name: /WO-590/ }).click();
    await finish();
    await expect(page.getByText("WO-590", { exact: true }).first()).toBeVisible();
    await open("link");
    await form.getByRole("button", { name: t("desk.clearSite") }).click();
    await finish();
    await expect(page.getByRole("main").getByText("WO-590", { exact: true })).toHaveCount(0);
    await open("comment");
    await form.getByRole("textbox", { name: t("desk.commentBody") }).fill("Vendor confirmed");
    await form.getByRole("checkbox", { name: t("desk.internalNote") }).check();
    await finish();
    for (const next of ["IN_PROGRESS", "RESOLVED"]) {
      await open("transition");
      await form.getByRole("combobox", { name: t("desk.newStatus") }).selectOption(next);
      await finish();
    }
    await open("acceptance");
    await form.getByRole("combobox", { name: t("desk.outcome") }).selectOption("CUSTOMER_DECLINED");
    await form.getByRole("combobox", { name: t("desk.channel") }).selectOption("PHONE");
    await form.getByRole("textbox", { name: t("desk.acceptedBy") }).fill("Jo");
    await expect(submit).toBeDisabled();
    await form.getByRole("textbox", { name: t("desk.note") }).fill("Still audible");
    await finish();
    await page.reload();
    await page.getByText(row.title, { exact: true }).first().click();
    await expect(page.getByText(/Still audible/)).toBeVisible();
    await expect(page.getByText(/Vendor confirmed/)).toBeVisible();
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});

test("the staff queue recovers from a failed read and honors a tenant refusal", async ({ page }) => {
  const screen = await mount(page, ["served_support_desk"]);
  const pending = Promise.withResolvers<void>();
  let stage = "loading";
  await installFaultClock(page, (req) => new URL(req.url()).pathname === list);
  await mockRoute(page, "get", list, async () => {
    if (stage === "loading") {
      await pending.promise;
      stage = "failed";
    }
    if (stage === "failed") return { status: 503, json: failure("unavailable") };
    if (stage === "refused") return { status: 403, json: failure("forbidden") };
    return { status: 200, json: { items: [], total: 0, next_cursor: null } };
  });
  try {
    await page.goto("/support", { waitUntil: "domcontentloaded" });
    await expect(page.getByRole("main").locator('[aria-busy="true"]').first()).toBeVisible();
    pending.resolve();
    const retry = page.getByRole("button", { name: t("common.retry"), exact: true }).first();
    await expect(retry).toBeVisible();
    stage = "empty";
    await retry.click();
    await expect(page.getByText(t("desk.empty"), { exact: true })).toBeVisible();
    stage = "refused";
    await page.reload();
    await expect(page.getByText(t("desk.empty"), { exact: true })).toHaveCount(0);
    await expect(page.getByRole("button", { name: t("desk.action.create") })).toHaveCount(0);
    expect(screen.unexpected).toEqual([]);
  } finally {
    pending.resolve();
    screen.release();
  }
});
