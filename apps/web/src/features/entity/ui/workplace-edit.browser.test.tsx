// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { chromium, type Browser, type Locator, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { browserTestOptimizeDeps } from "../../../lib/browser-test";
import { INSURANCE_STATUS, INSURER, label } from "../../../lib/labels";
import { INFO_LABEL } from "../present";
import { commandStub, editPage, entityApiStub } from "./workplace-edit.browser-fixture";

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false,
    cacheDir: ".cache/workplace-edit-test",
    logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: {
      host: "127.0.0.1",
      port: 0,
      watch: null,
      hmr: false,
      fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] },
    },
    plugins: [
      {
        name: "workplace-edit-test",
        enforce: "pre",
        resolveId: (id, importer) =>
          id === "/workplace-edit-test.js"
            ? "\0workplace-edit-test"
            : /(?:^|\/)lib\/react\/command(?:\.ts)?$/.test(id)
              ? "\0command-stub"
              : (id === "../api" && importer?.includes("/features/entity/")) || /(?:^|\/)features\/entity\/api(?:\.ts)?$/.test(id)
                ? "\0entity-api-stub"
                : undefined,
        load: (id) => ({ "\0command-stub": commandStub, "\0entity-api-stub": entityApiStub, "\0workplace-edit-test": editPage })[id],
        configureServer: (vite) => {
          vite.middlewares.use((req, res, next) => {
            if (req.url?.split("?")[0] !== "/workplace-edit-test") return next();
            res.setHeader("Content-Type", "text/html");
            res.end(
              '<html lang="ko"><title>Workplace edit</title><div id="root"></div><script type="module" src="/workplace-edit-test.js"></script></html>',
            );
          });
        },
      },
    ],
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  page.on("pageerror", (e) => { throw e; });
  page.setDefaultTimeout(10_000);
}, 60_000);

afterAll(async () => {
  await browser?.close();
  await server?.close();
});

/** Opens the sheet of that mode and waits for it. */
const openSheet = async (query: string, name?: string) => {
  await page.goto(`${server.resolvedUrls!.local[0]}workplace-edit-test?mode=${query}`);
  const dialog = page.getByRole("dialog", { name, exact: true });
  await dialog.waitFor();
  return dialog;
};

test("workplace first entry saves openedOn without asking effective date or reason", async () => {
  const openedLabel = t("workplace.field.openedOn");
  const title = t("uiRecordActions.of", { field: openedLabel, verb: t("composer.verb.enter") });
  const dialog = await openSheet("first", title);

  expect(await dialog.getByRole("textbox", { name: new RegExp(`^${openedLabel}`) }).count()).toBe(1);
  expect(await dialog.getByRole("textbox", { name: new RegExp(`^${t("entity.edit.from")}`) }).count()).toBe(0);
  expect(await dialog.getByRole("radiogroup", { name: new RegExp(t("entity.edit.reason")) }).count()).toBe(0);
  expect(await dialog.getByText(/처음 기록\s*$/).count()).toBe(0);

  const enterButton = dialog.getByRole("button", { name: t("composer.verb.enter"), exact: true });
  expect(await enterButton.getAttribute("aria-disabled")).toBe("true");

  const openedBox = dialog.getByRole("textbox", { name: new RegExp(`^${openedLabel}`) });
  await openedBox.fill("2020-03-02");
  await openedBox.blur();
  expect(await enterButton.getAttribute("aria-disabled")).toBeNull();
  await enterButton.click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { closedFlag?: boolean }).closedFlag)).toBe(true);

  const saved = await page.evaluate(() => (window as unknown as { savedBody?: unknown }).savedBody);
  expect(saved).toEqual({
    workplaceId: "wp-1",
    body: expect.objectContaining({
      name: "Head Office",
      opened_on: "2020-03-02",
      effective_from: "2026-01-01",
      reason_code: "ENTRY_CORRECTION",
      expected_version: 2,
    }),
  });
  expect(await page.evaluate(() => (window as unknown as { announcedMsg?: string }).announcedMsg)).toBe(
    t("entityRecord.revise.entered", { field: openedLabel }),
  );
});

// During setup the day the workplace was saved stands in for an opening date nobody entered: it is entered from blank, not corrected.
test("an opening date nobody entered is entered from blank, never offered as the recorded one", async () => {
  const openedLabel = t("workplace.field.openedOn");
  const title = t("uiRecordActions.of", { field: openedLabel, verb: t("composer.verb.enter") });
  const dialog = await openSheet("unentered", title);
  const openedBox = dialog.getByRole("textbox", { name: new RegExp(`^${openedLabel}`) });
  expect(await openedBox.inputValue()).toBe("");
  expect(await dialog.getByText(t("entityOps.info.openedHint", { date: "2026-01-01" })).count()).toBe(0);
  await openedBox.fill("2015-03-02");
  await openedBox.blur();
  await dialog.getByRole("button", { name: t("composer.verb.enter"), exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { closedFlag?: boolean }).closedFlag)).toBe(true);
  const saved = await page.evaluate(() => (window as unknown as { savedBody?: unknown }).savedBody);
  expect(saved).toEqual({
    workplaceId: "wp-1",
    body: expect.objectContaining({ opened_on: "2015-03-02", effective_from: "2026-01-01", reason_code: "ENTRY_CORRECTION" }),
  });
});

/** Presses save and gives what was sent. */
const savedBy = async (dialog: Locator) => {
  await dialog.getByRole("button", { name: t("entity.edit.save"), exact: true }).click();
  await page.waitForFunction(() => (window as unknown as { closedFlag?: boolean }).closedFlag);
  return page.evaluate(() => (window as unknown as { savedBody?: { body: Record<string, unknown> } }).savedBody?.body);
};
const fromBox = (dialog: Locator) => dialog.getByRole("textbox", { name: new RegExp(`^${t("entity.edit.from")}`) });
const reasons = (dialog: Locator) => dialog.getByRole("radiogroup", { name: new RegExp(t("entity.edit.reason")) });

// A date of its own put the corrected day before the state in force, where the page never showed it.
test.each([["backdated", "2026-01-01", 4], ["scheduled&field=openedOn", "2026-04-01", 3]] as const)(
  "an opening date is corrected in the record that holds it, with no date or reason asked (%s)",
  async (mode, from, version) => {
    const openedLabel = t("workplace.field.openedOn");
    const dialog = await openSheet(`${mode}&setup=0`, t("uiRecordActions.of", { field: openedLabel, verb: t("uiRecordVerbs.verb.correct") }));
    expect(await fromBox(dialog).count()).toBe(0);
    expect(await reasons(dialog).count()).toBe(0);
    await dialog.getByRole("textbox", { name: new RegExp(`^${openedLabel}`) }).fill("2015-03-02");
    expect(await savedBy(dialog)).toMatchObject({ opened_on: "2015-03-02", effective_from: from, reason_code: "ENTRY_CORRECTION", expected_version: version });
  },
);

test("a wrong entry is corrected in the state in force; a change asks from when", async () => {
  const phoneLabel = INFO_LABEL.phone();
  const dialog = await openSheet("backdated&field=phone&setup=0", t("uiRecordActions.of", { field: phoneLabel, verb: t("uiRecordActions.edit") }));
  await dialog.getByRole("textbox", { name: new RegExp(`^${phoneLabel}`) }).fill("02-1234-5678");
  await reasons(dialog).getByText(t("workplace.reason.CONTACT_CHANGE"), { exact: true }).click();
  expect(await fromBox(dialog).count()).toBe(1);
  expect(await dialog.getByRole("button", { name: t("entity.edit.save"), exact: true }).getAttribute("aria-disabled")).toBe("true");
  await reasons(dialog).getByText(t("workplace.reason.ENTRY_CORRECTION"), { exact: true }).click();
  expect(await fromBox(dialog).count()).toBe(0);
  expect(await savedBy(dialog)).toMatchObject({ phone: "+82212345678", effective_from: "2026-01-01", reason_code: "ENTRY_CORRECTION", expected_version: 4 });
});

// A correction of the state in force would be undone on the planned day, and the server refuses it.
test("with a change planned, a correction asks from when", async () => {
  const phoneLabel = INFO_LABEL.phone();
  const dialog = await openSheet("scheduled&setup=0", t("uiRecordActions.of", { field: phoneLabel, verb: t("uiRecordActions.edit") }));
  await reasons(dialog).getByText(t("workplace.reason.ENTRY_CORRECTION"), { exact: true }).click();
  expect(await fromBox(dialog).count()).toBe(1);
});

test("revising another workplace field when openedOn is unchanged allows CONTACT_CHANGE", async () => {
  const phoneLabel = INFO_LABEL.phone();
  const title = t("uiRecordActions.of", { field: phoneLabel, verb: t("uiRecordActions.edit") });
  const dialog = await openSheet("phone&setup=0", title);

  await dialog.getByRole("textbox", { name: new RegExp(`^${phoneLabel}`) }).fill("02-1234-5678");
  await dialog.getByRole("textbox", { name: new RegExp(`^${t("entity.edit.from")}`) }).fill("2026-04-01");
  const reasonGroup = dialog.getByRole("radiogroup", { name: new RegExp(t("entity.edit.reason")) });
  await reasonGroup.getByText(t("workplace.reason.CONTACT_CHANGE"), { exact: true }).click();

  const saveButton = dialog.getByRole("button", { name: t("entity.edit.save"), exact: true });
  expect(await saveButton.getAttribute("aria-disabled")).toBeNull();
  await saveButton.click();
  await page.waitForFunction(() => (window as unknown as { closedFlag?: boolean }).closedFlag);
  expect(await page.evaluate(() => (window as unknown as { insuranceWrites?: number }).insuranceWrites ?? 0)).toBe(0);
});

test("in setup a rename saves at once, as an entry correction of the record, with no date or reason asked", async () => {
  const dialog = await openSheet("name");
  const nameLabel = INFO_LABEL.name();
  await dialog.getByRole("textbox", { name: new RegExp(`^${nameLabel}`) }).fill("Second Site");
  expect(await dialog.getByRole("textbox", { name: new RegExp(`^${t("entity.edit.from")}`) }).count()).toBe(0);
  expect(await dialog.getByRole("radiogroup", { name: new RegExp(t("entity.edit.reason")) }).count()).toBe(0);
  const saveButton = dialog.getByRole("button", { name: t("entity.edit.save"), exact: true });
  expect(await saveButton.getAttribute("aria-disabled")).toBeNull();
  await saveButton.click();
  await page.waitForFunction(() => (window as unknown as { closedFlag?: boolean }).closedFlag);
  const saved = await page.evaluate(() => (window as unknown as { savedBody?: unknown }).savedBody);
  expect(saved).toEqual({
    workplaceId: "wp-1",
    body: expect.objectContaining({
      name: "Second Site", effective_from: "2026-01-01", reason_code: "ENTRY_CORRECTION", expected_version: 2,
      // The save replaces the whole workplace, so the contacts the read gave go back with the new name.
      representative_name: "Representative A", mobile: "+821012340000", email: "place@example.com",
    }),
  });
});

test("in setup a workplace the import drafted (no opening date, no address) is renamed on its own", async () => {
  const dialog = await openSheet("draft");
  const nameLabel = INFO_LABEL.name();
  await dialog.getByRole("textbox", { name: new RegExp(`^${nameLabel}`) }).fill("Second Site");
  const saveButton = dialog.getByRole("button", { name: t("entity.edit.save"), exact: true });
  expect(await saveButton.getAttribute("aria-disabled")).toBeNull();
  await saveButton.click();
  await page.waitForFunction(() => (window as unknown as { closedFlag?: boolean }).closedFlag);
  const saved = await page.evaluate(() => (window as unknown as { savedBody?: { body: Record<string, unknown> } }).savedBody);
  expect(saved?.body).toMatchObject({ name: "Second Site", address: null, reason_code: "ENTRY_CORRECTION", expected_version: 2 });
  // What is not known yet is left out of the request: the server keeps the draft until it is.
  expect(JSON.parse(JSON.stringify(saved?.body ?? {}))).not.toHaveProperty("opened_on");
});

test("a change dated on a scheduled one builds on it and names the newest version read", async () => {
  const phoneLabel = INFO_LABEL.phone();
  const dialog = await openSheet("scheduled&setup=0", t("uiRecordActions.of", { field: phoneLabel, verb: t("uiRecordActions.edit") }));
  await dialog.getByRole("textbox", { name: new RegExp(`^${phoneLabel}`) }).fill("02-555-0178");
  const from = dialog.getByRole("textbox", { name: new RegExp(`^${t("entity.edit.from")}`) });
  const save = dialog.getByRole("button", { name: t("entity.edit.save"), exact: true });
  await dialog.getByRole("radiogroup", { name: new RegExp(t("entity.edit.reason")) }).getByText(t("workplace.reason.CONTACT_CHANGE"), { exact: true }).click();
  // The form says from which day before one is entered, and an earlier one is held.
  await dialog.getByText(t("entityRecord.revise.beforeScheduled", { date: fmtDate("2026-04-01") })).waitFor();
  await from.fill("2026-03-31");
  await from.blur();
  expect(await dialog.getByText(t("entityRecord.revise.beforeScheduled", { date: fmtDate("2026-04-01") })).count()).toBe(1);
  expect(await save.getAttribute("aria-disabled")).toBe("true");
  await from.fill("2026-04-01");
  await save.click();
  await page.waitForFunction(() => (window as unknown as { closedFlag?: boolean }).closedFlag);
  const saved = await page.evaluate(() => (window as unknown as { savedBody?: unknown }).savedBody);
  expect(saved).toEqual({
    workplaceId: "wp-1",
    body: expect.objectContaining({ name: "Seoul HQ", phone: "+8225550178", effective_from: "2026-04-01", expected_version: 3 }),
  });
});

// The server keeps what a row leaves out, and an insurer nobody touched (one that ended, one without a record) holds no save back.
test("a corrected insurance number goes alone, on the newest change, beside what is planned", async () => {
  const dialog = await openSheet("insurance&setup=0");
  const planned = dialog.getByLabel(t("entityRecord.history.scheduledWhat"));
  expect(await planned.getByRole("term").textContent()).toBe(t("entityOps.insurance.from", { date: fmtDate("2027-01-01"), insurer: label(INSURER, "EI") }));
  expect(await planned.getByRole("definition").textContent()).toBe(`${label(INSURANCE_STATUS, "ESTABLISHED")} · 123-45-67890-2`);
  const saveButton = dialog.getByRole("button", { name: t("entity.edit.save"), exact: true });
  await dialog.getByRole("textbox", { name: new RegExp(`^${t("entity.edit.from")}`) }).fill("2026-04-01");
  await dialog.getByRole("radiogroup", { name: new RegExp(t("entity.edit.reason")) }).getByText(t("workplace.reason.INSURANCE_NUMBER"), { exact: true }).click();
  expect(await saveButton.getAttribute("aria-disabled")).toBe("true");
  const row = (insurer: string) => dialog.getByRole("group", { name: label(INSURER, insurer), exact: true });
  await row("NHIS").waitFor();
  await row("EI").getByRole("textbox", { name: new RegExp(`^${t("workplace.field.mgmtNo")}`) }).fill("12345678909");
  // Dated before the record it corrects, the change ends where that record starts, and the form says so.
  const from = dialog.getByRole("textbox", { name: new RegExp(`^${t("entity.edit.from")}`) });
  const until = dialog.getByText(t("entityOps.insurance.until", { date: fmtDate("2026-01-01") }), { exact: true });
  await from.fill("2025-12-01");
  await until.waitFor();
  await from.fill("2026-04-01");
  await until.waitFor({ state: "detached" });
  await saveButton.click();
  await page.waitForFunction(() => (window as unknown as { closedFlag?: boolean }).closedFlag);
  expect(await page.evaluate(() => (window as unknown as { savedInsurance?: unknown }).savedInsurance)).toEqual({
    effective_from: "2026-04-01", reason_code: "INSURANCE_NUMBER", expected_version: 5,
    insurers: [{ insurer: "EI", status: "ESTABLISHED", mgmt_no: "12345678909" }],
  });
});
