// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import type { components } from "@console/api";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { AT, failure, id } from "./fixtures";
import { mockRoute } from "./route";
import { mount, list, detail, branch, operator, ticketFixture } from "./support-desk-fixtures";
type S = components["schemas"];
test("authorized staff reclassify a ticket and correct their own note after reviewing a conflict", async ({
  page,
}) => {
  const screen = await mount(page, ["served_support_desk", "served_support_comment"]);
  const ticket = ticketFixture();
  const note: S["SupportTicketComment"] = {
    id: id(990),
    ticket_id: ticket.id,
    body: "Warranty unverified",
    author_name: operator.label,
    author_user_id: operator.id,
    created_at: AT,
    is_internal_note: true,
    can_correct: true,
    revision: 0,
  };
  const record: S["SupportTicketDetail"] = {
    ticket,
    body: "Original request",
    comments: [
      note,
      { ...note, id: id(991), body: "Customer declined", is_internal_note: false, can_correct: false },
    ],
    branch_name: branch.label,
    acceptances: [],
  };
  const history: S["SupportTicketRevisionPage"] = { items: [], next_offset: null };
  let conflict = true;
  await mockRoute(page, "get", list, () => ({
    status: 200,
    json: { items: [ticket], total: 1, next_cursor: null },
  }));
  await mockRoute(page, "get", detail, () => ({ status: 200, json: record }));
  await mockRoute(page, "get", "/api/v1/support/tickets/{id}/revision-history", () => ({
    status: 200,
    json: history,
  }));
  await mockRoute(page, "post", "/api/v1/support/tickets/{id}/classification", (req) => {
    const data = req.postDataJSON();
    expect(data).toEqual({
      expected_updated_at: ticket.updated_at,
      category: "COMPLAINT",
      priority: "URGENT",
      reason: "Customer escalation",
    });
    expect(req.headers()["idempotency-key"]).toBeTruthy();
    history.items.unshift({
      kind: "classification",
      revision: 1,
      actor_name: operator.label,
      occurred_at: AT,
      reason: data.reason,
      old_category: ticket.category,
      new_category: data.category,
      old_priority: ticket.priority,
      new_priority: data.priority,
    });
    ticket.category = data.category;
    ticket.priority = data.priority;
    return { status: 200, json: record };
  });
  await mockRoute(page, "post", "/api/v1/support/tickets/{id}/comments/{comment_id}/corrections", (req) => {
    const data = req.postDataJSON();
    expect(req.url()).toContain(note.id);
    expect(data.expected_revision).toBe(note.revision);
    if (conflict) {
      conflict = false;
      note.body = "Vendor checking";
      note.revision = 1;
      return { status: 409, json: failure("conflict") };
    }
    history.items.unshift({
      kind: "comment",
      revision: 2,
      actor_name: operator.label,
      occurred_at: AT,
      reason: data.reason,
      original_body: note.body,
      corrected_body: data.body,
    });
    note.body = data.body;
    note.revision = 2;
    return { status: 200, json: record };
  });
  try {
    await page.goto("/support");
    await page.getByText(ticket.title, { exact: true }).first().click();
    const edit = page.getByRole("button", { name: t("desk.revise.comment"), exact: true }),
      form = page.getByRole("dialog"),
      submit = form.locator("button[type=submit]");
    await expect(edit).toHaveCount(1);
    await page.getByRole("button", { name: t("desk.revise.class") }).click();
    await form.getByRole("combobox", { name: t("desk.category") }).selectOption("COMPLAINT");
    await form.getByRole("combobox", { name: t("desk.priority") }).selectOption("URGENT");
    await expect(submit).toBeDisabled();
    await form.getByRole("textbox", { name: t("desk.revise.reason") }).fill("Customer escalation");
    await submit.click();
    await expect(form).toHaveCount(0);
    await edit.click();
    const corrected = form.getByRole("textbox", { name: t("desk.revise.text") });
    const reason = form.getByRole("textbox", { name: t("desk.revise.reason") });
    await corrected.fill("Vendor confirmed");
    await reason.fill("Phone confirmation");
    await submit.click();
    await form.getByRole("button", { name: t("desk.reload") }).click();
    await expect(form).toHaveCount(0);
    await edit.click();
    await expect(corrected).toHaveValue("Vendor checking");
    await expect(reason).toHaveValue("");
    await corrected.fill("Confirmed by vendor");
    await reason.fill("Written confirmation");
    await submit.click();
    await expect(form).toHaveCount(0);
    await page.reload();
    await page.getByText(ticket.title, { exact: true }).first().click();
    await page.getByRole("button", { name: t("desk.revise.history") }).click();
    const trail = page.getByRole("region", { name: t("desk.revise.history") });
    await expect(trail.getByText(/Written confirmation/)).toBeVisible();
    await expect(trail.getByText(/Vendor checking/)).toBeVisible();
    await expect(trail.getByText(/Confirmed by vendor/)).toBeVisible();
    await expect(trail.getByText(/Customer escalation/)).toBeVisible();
    await expect(page.getByText("Original request", { exact: true })).toBeVisible();
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
