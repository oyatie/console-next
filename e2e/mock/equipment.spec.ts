// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { fits } from "../a11y";
import { AT, failure, id } from "./fixtures";
import { mockRoute } from "./route";
import { asset, assetId, rental, unit, unitId, branch, setup, submit, type S } from "./equipment-fixtures";

test("equipment operator edits the asset and requests a transfer with a reason", async ({ page }) => {
  const screen = await setup(page, ["served_equipment", "equipment_register_edit"]);
  const row = { ...asset };
  const transfers: S["OwnershipTransfer"][] = [];
  await mockRoute(page, "get", "/api/v1/equipment/{id}", () => ({ status: 200, json: row }));
  await mockRoute(page, "get", "/api/v1/equipment/list", () => ({
    status: 200,
    json: { items: [row], total: 1, offset: 0, limit: 25 },
  }));
  await mockRoute(page, "patch", "/api/v1/equipment/{id}", (req) => {
    const d = req.postDataJSON();
    expect(req.headers()["if-match"]).toBe(`"${row.updated_at}"`);
    expect(d).toMatchObject({ model: "F26" });
    row.model = d.model;
    return { status: 204 };
  });
  await mockRoute(page, "get", "/api/v1/equipment/{id}/ownership-transfer-requests", () => ({
    status: 200,
    json: { items: transfers },
  }));
  await mockRoute(page, "post", "/api/v1/equipment/{id}/ownership-transfer-requests", (req) => {
    const body = req.postDataJSON();
    expect(body).toEqual({ to_owner: "Harbor", reason: "Sale agreement" });
    const request: S["OwnershipTransfer"] = {
      id: id(889),
      branch_id: branch,
      equipment_id: assetId,
      from_owner: "Depot",
      to_owner: body.to_owner,
      reason: body.reason,
      status: "PENDING",
      current_step: "sending_org_admin",
      approval_line: [],
      requested_at: AT,
    };
    transfers.push(request);
    return { status: 201, json: request };
  });
  try {
    await page.goto("/equipment");
    await page.getByText(asset.equipment_no, { exact: true }).first().click();
    await page.getByRole("link", { name: t("equipment.openAsset") }).click();
    await page.getByRole("button", { name: t("equipment.command.edit"), exact: true }).click();
    await page
      .getByRole("dialog")
      .getByRole("textbox", { name: t("equipment.field.model"), exact: false })
      .fill("F26");
    await submit(page).click();
    await expect(page.getByText("F26", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: t("equipment.tab.ownership") }).click();
    await page.getByRole("button", { name: t("equipment.command.transfer"), exact: true }).click();
    await page
      .getByRole("dialog")
      .getByRole("textbox", { name: t("equipment.field.to_owner") })
      .fill("Harbor");
    await page
      .getByRole("dialog")
      .getByRole("textbox", { name: t("equipment.field.reason") })
      .fill("Sale agreement");
    await submit(page).click();
    await expect(page.getByText(/Sale agreement/)).toBeVisible();
    await fits(page, "equipment record");
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
test("rental approver follows a case from the register and cannot dispatch with approval alone", async ({ page }) => {
  const screen = await setup(page, ["served_rentals", "served_rental_record", "equipment_3r_approve"]);
  const row = { ...rental };
  await mockRoute(page, "get", "/api/v1/equipment-3r/rental-cases", () => ({ status: 200, json: [row] }));
  await mockRoute(page, "get", "/api/v1/equipment-3r/rental-cases/{case_id}", () => ({ status: 200, json: row }));
  await mockRoute(page, "post", "/api/v1/equipment-3r/rental-cases/{case_id}/approval", (req) => {
    expect(req.postDataJSON()).toEqual({ decision: "APPROVED" });
    row.status = "APPROVED";
    row.approval = { decision: "APPROVED", decidedAt: AT };
    return { status: 200, json: row };
  });
  try {
    await page.goto("/equipment-3r/rental-cases");
    await page.getByText(row.customerName, { exact: true }).first().click();
    await page.getByRole("link", { name: t("equipment.openRental") }).click();
    await page.getByRole("button", { name: t("equipment.command.approval"), exact: true }).click();
    await expect(submit(page)).toBeDisabled();
    await page
      .getByRole("dialog")
      .getByRole("combobox", { name: t("equipment.field.decision") })
      .selectOption("APPROVED");
    await submit(page).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await page.reload();
    await expect(page.getByText(t("equipment.code.APPROVED"), { exact: true }).first()).toBeVisible();
    await expect(page.getByRole("button", { name: t("equipment.command.dispatch") })).toHaveCount(0);
    await fits(page, "rental decision");
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
test("rental unit register opens history and bounds the list to a server page", async ({ page }) => {
  const screen = await setup(page, ["served_rentals"], branch);
  await mockRoute(page, "get", "/api/v1/equipment-3r/units", (req) => {
    expect(new URL(req.url()).searchParams.get("limit")).toBe("26");
    expect(new URL(req.url()).searchParams.get("visible_only")).toBe("true");
    return { status: 200, json: [unit] };
  });
  await mockRoute(page, "get", "/api/v1/equipment-3r/units/{unit_id}", {
    status: 200,
    json: { ...unit, createdAt: AT, updatedAt: AT },
  });
  await mockRoute(page, "get", "/api/v1/equipment-3r/units/{unit_id}/history", {
    status: 200,
    json: [{ aggregateKind: "unit", aggregateId: unitId, actorId: id(884), transition: "AVAILABLE", occurredAt: AT }],
  });
  try {
    await page.goto("/equipment-3r/units");
    await page.getByText(unit.serialNo, { exact: true }).first().click();
    await expect(page.getByText(t("equipment.field.acquisitionCostMinor"))).toBeVisible();
    await expect(page.getByRole("button", { name: t("equipment.registerUnit") })).toHaveCount(0);
    await fits(page, "rental unit");
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
test("equipment import refuses before write then accepts the replacement workbook and shows row findings", async ({
  page,
}) => {
  const screen = await setup(page, ["served_equipment_import"]);
  let attempts = 0;
  await mockRoute(page, "post", "/api/v1/equipment/import", (req) => {
    attempts++;
    expect(req.headers()["content-type"]).toContain("multipart/form-data");
    return attempts === 1
      ? { status: 422, json: failure("validation") }
      : {
          status: 200,
          json: {
            input_rows: 3,
            equipment_count: 2,
            added: 1,
            updated: 1,
            unchanged: 0,
            orphaned: 0,
            errors: [{ sheet: "Master", row: 3, message: "Invalid equipment number" }],
          },
        };
  });
  try {
    await page.goto("/equipment/import");
    const upload = page.locator('input[type="file"]');
    await upload.setInputFiles({
      name: "bad.xlsx",
      mimeType: "application/octet-stream",
      buffer: Buffer.from("invalid"),
    });
    await page.getByRole("button", { name: t("equipment.reviewUpload") }).click();
    await submit(page).click();
    await expect(page.getByRole("alert").last()).toBeVisible();
    await page.getByRole("dialog").press("Escape");
    await upload.setInputFiles({
      name: "corrected.xlsx",
      mimeType: "application/octet-stream",
      buffer: Buffer.from("corrected"),
    });
    await page.getByRole("button", { name: t("equipment.reviewUpload") }).click();
    await submit(page).click();
    await expect(page.getByText(/Invalid equipment number/)).toBeVisible();
    expect(attempts).toBe(2);
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
test("unenrolled equipment links refuse before reading tenant registers", async ({ page }) => {
  const screen = await setup(page, []);
  try {
    for (const url of ["/equipment", "/equipment-3r/units", "/equipment/import"]) {
      await page.goto(url);
      await expect(page.getByRole("main")).toBeVisible();
      await expect(page.getByText(t("equipment.empty"), { exact: true })).toHaveCount(0);
    }
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});

test("workbook with confirmed application shows its request key and prevents another submission", async ({ page }) => {
  const screen = await setup(page, ["served_equipment_import"]);
  let requestKey = "";
  let writes = 0;
  await page.route("**/api/v1/equipment/import", async (route) => {
    writes++;
    requestKey = route.request().headers()["idempotency-key"] ?? "";
    await route.fulfill({ status: 409, json: failure("command_applied") });
  });
  try {
    await page.goto("/equipment/import");
    await page
      .locator('input[type="file"]')
      .setInputFiles({ name: "ledger.xlsx", mimeType: "application/octet-stream", buffer: Buffer.from("receipt") });
    await page.getByRole("button", { name: t("equipment.reviewUpload") }).click();
    await submit(page).click();
    await expect(page.getByText(t("equipment.recovered"))).toBeVisible();
    expect(requestKey).toBeTruthy();
    await expect(page.getByRole("status").getByText(requestKey, { exact: false })).toBeVisible();
    await expect(page.getByRole("button", { name: t("equipment.reviewUpload") })).toBeDisabled();
    expect(writes).toBe(1);
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
