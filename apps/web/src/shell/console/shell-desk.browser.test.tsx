// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { settleFonts, type Page } from "../../lib/browser-test";
import { frames, nameMismatches, pageFrame, phoneShellFixture, type Held } from "./shell-phone.browser-fixture";

let shell: Awaited<ReturnType<typeof phoneShellFixture>>;
let page: Page;

beforeAll(async () => {
  shell = await phoneShellFixture();
  page = shell.page;
}, 60_000);

afterAll(async () => {
  await shell?.close();
});

const openPhoneShell = (...args: Parameters<typeof shell.open>) => shell.open(...args);

/** Where each drawn part of the desktop chrome sits, by its look and, for tabs and status segments, its text. */
const chromePlaces = () => page.evaluate(() => Object.fromEntries(
  [...document.querySelectorAll("[data-console-shell] header > *, [data-console-shell] li, [data-console-shell] footer *")]
    .map(el => {
      const key = el.matches("header > *")
        ? (/scope(?:Chip|Wrap)/.test(el.className) ? "scope" : el.className)
        : `${el.className}|${el.textContent}`;
      return [key, el.getBoundingClientRect()] as const;
    })
    .filter(([, r]) => r.width > 0)
    .map(([key, r]) => [key, `${Math.round(r.x)},${Math.round(r.y)}`]),
));

const desktopHolds: [string, (hold: Held) => Parameters<typeof openPhoneShell>[1]][] = [
  ["the session restores", hold => ({ restore: hold })],
  ["/api/v1/users/me lands", hold => ({ held: { ...hold, path: "/api/v1/users/me" } })],
  ["/api/v1/users/me fails", hold => ({ held: { ...hold, path: "/api/v1/users/me" }, refused: "/api/v1/users/me" })],
  ["/api/v1/access/me lands", hold => ({ held: { ...hold, path: "/api/v1/access/me" } })],
  ["/api/v1/users/me lands after /api/v1/access/me fails", hold => ({ held: { ...hold, path: "/api/v1/users/me" }, refused: "/api/v1/access/me" })],
];

for (const [what, hold] of desktopHolds) test(`on a desktop neither the page nor any chrome drawn moves when ${what}`, async () => {
  const requested = Promise.withResolvers<void>(), answered = Promise.withResolvers<void>();
  const options = { ...hold({ asked: requested.resolve, done: answered.promise }), width: 1440 };
  // A refused read falls back to the menu a returning reader was last shown, so the reader has opened the page before.
  // With no menu remembered, the top bar draws the read's failure notice and grows taller; these cases do not cover that.
  if (options.refused) await (await openPhoneShell("LINKED", { width: 1440 })).getByRole("link").first().waitFor();
  const opened = openPhoneShell("LINKED", options);
  // A failure before the release below closes the page under this open; its own error would only repeat that one.
  opened.catch(() => {});
  try {
    await requested.promise;
    await page.locator("#main").waitFor();
    await frames(page);
    // This measurement precedes the fixture readiness check while the request is held.
    await settleFonts(page);
    const [before, frame] = [await chromePlaces(), await pageFrame(page)];

    answered.resolve();
    // Settled once the tabs, the brand and the menu draw: the brand is the tenant's name, the remembered one when the
    // reader's own read is refused.
    await page.locator("[data-workspace-tab]").first().waitFor();
    await page.getByRole("link", { name: "Saeon", exact: true }).waitFor();
    await page.getByRole("navigation", { name: t("shell.nav"), exact: true }).getByRole("link").first().waitFor();
    await frames(page);
    const after = await chromePlaces();
    expect(Object.fromEntries(Object.keys(before).map(key => [key, after[key] ?? "gone"]))).toEqual(before);
    expect(await pageFrame(page)).toEqual(frame);
  } finally { answered.resolve(); }
});

// The frame never sends the tenant reader's read for an operator, so waiting on it would hold the chrome for good.
test("on a desktop an operator's chrome draws without the tenant reader's read", async () => {
  await openPhoneShell("LINKED", { width: 1440, operator: true });
  await page.locator("[data-workspace-tab]").first().waitFor();
  await expect.poll(() => page.locator("[data-console-shell] footer").count()).toBe(1);
  expect(await page.evaluate(() => (window as { refusedTenantReads?: string[] }).refusedTenantReads ?? [])).toEqual([]);
});

const menu = () => page.getByRole("navigation", { name: t("shell.nav"), exact: true });

test("on a desktop a returning reader's bar and its menu landmark draw while the reader's own read is out", async () => {
  await (await openPhoneShell("LINKED", { width: 1440 })).getByRole("link").first().waitFor();
  const asked = Promise.withResolvers<void>(), done = Promise.withResolvers<void>();
  const opened = openPhoneShell("LINKED", { width: 1440, held: { path: "/api/v1/users/me", asked: asked.resolve, done: done.promise } });
  opened.catch(() => {});
  try {
    await asked.promise;
    // The remembered tenant names the brand, so nothing after it moves when the read lands (the no-move cases above).
    await element(page.getByRole("banner").getByRole("link", { name: "Saeon", exact: true })).toBeVisible();
    await element(menu()).toBeVisible();
    await element(page.locator("#console-top-account")).toBeVisible();
  } finally { done.resolve(); }
  await opened;
  await element(menu().getByRole("link").first()).toBeVisible();
});

test("on a desktop a returning employee's account grows from its end as their own read adds their unit and position, and the date beside it shows only then", async () => {
  await (await openPhoneShell("LINKED", { width: 1440 })).getByRole("link").first().waitFor();
  const asked = Promise.withResolvers<void>(), done = Promise.withResolvers<void>();
  const opened = openPhoneShell("LINKED", { width: 1440, profile: { employee_org_unit: "People Ops", employee_position: "associate" },
    held: { path: "/api/v1/users/me", asked: asked.resolve, done: done.promise } });
  opened.catch(() => {});
  const account = page.locator("#console-top-account");
  const date = page.locator('[data-console-shell] header [class*="dateText"]');
  // Every part of the bar but the cluster at its end, which the account's name widens, and the account's own end.
  const places = async () => {
    const box = (await account.boundingBox())!;
    return { ...Object.fromEntries(Object.entries(await chromePlaces()).filter(([key]) => !key.includes("metaCluster"))), accountEnd: Math.round(box.x + box.width) };
  };
  try {
    await asked.promise;
    await element(account).toBeVisible();
    await element(date).toBeHidden();
    await frames(page);
    const before = await places();
    done.resolve();
    await element(account).toContainText("People Ops associate");
    await element(date).toBeVisible();
    await frames(page);
    const after: Record<string, unknown> = await places();
    expect(Object.fromEntries(Object.keys(before).map(key => [key, after[key] ?? "gone"]))).toEqual(before);
  } finally { done.resolve(); }
  await opened;
});

test("on a desktop the to-do link says when its count is still loading or cannot be read, as Classic's does", async () => {
  const asked = Promise.withResolvers<void>(), done = Promise.withResolvers<void>();
  const opened = openPhoneShell("LINKED", { width: 1440, held: { path: "/api/v1/me/action-inbox", asked: asked.resolve, done: done.promise } });
  opened.catch(() => {});
  try {
    await asked.promise;
    await element(menu().locator('a[href="/"]')).toHaveAccessibleName(t("shell.needsMe.loading"));
    expect(await nameMismatches(page)).toEqual([]);
  } finally { done.resolve(); }
  await opened;

  await openPhoneShell("LINKED", { width: 1440, refused: "/api/v1/me/action-inbox" });
  const todo = menu().locator('a[href="/"]');
  await element(todo).toHaveAccessibleName(t("shell.needsMe.unknown"));
  await element(todo.locator("data")).toHaveCount(0);
  expect(await nameMismatches(page)).toEqual([]);
});

test("on a desktop a counted to-do link is named as drawn and described in Classic's words, a lower bound with its plus", async () => {
  await openPhoneShell("LINKED", { width: 1440, inbox: { total: 1234, exact: false } });
  const todo = menu().locator('a[href="/"]');
  await element(todo).toHaveAccessibleName(`${t("shell.link.todo")} 99+`);
  await element(todo).toHaveAccessibleDescription(t("shell.needsMe.countMoreDescription", { count: 1234 }));
  await element(todo.locator("data")).toHaveText("99+");
  expect(await nameMismatches(page)).toEqual([]);

  await openPhoneShell("LINKED", { width: 1440, inbox: { total: 3, exact: true } });
  await element(menu().locator('a[href="/"]')).toHaveAccessibleName(t("shell.needsMe.count", { count: 3 }));
  await element(menu().locator('a[href="/"]')).toHaveAccessibleDescription(t("shell.needsMe.countDescription", { count: 3 }));
  expect(await nameMismatches(page)).toEqual([]);
});

test("on a desktop a record tab's close and the new-tab button wait for its title, and a refused record gets them back", async () => {
  const strip = page.getByRole("navigation", { name: t("shell.tabs.label"), exact: true });
  const close = (name: string) => strip.getByRole("button", { name: t("shell.tabs.closeOne", { name }), exact: true });
  const add = strip.getByRole("button", { name: t("shell.tabs.new"), exact: true });
  const standIn = t("shellRoutes.peopleCard");
  const asked = Promise.withResolvers<void>(), done = Promise.withResolvers<void>();
  await openPhoneShell("LINKED", { width: 1440, held: { path: "/api/v1/employees/p1", asked: asked.resolve, done: done.promise } });
  const accountClose = close(t("shell.profile"));
  await element(accountClose).toBeVisible();
  const accountCloseBox = await accountClose.boundingBox();
  const addBox = await add.boundingBox();
  try {
    await page.getByRole("button", { name: "go-person", exact: true }).click();
    await asked.promise;
    await frames(page);
    // Both sit after the stand-in title, which the record's name will widen.
    await element(strip.getByRole("link", { name: standIn, exact: true })).toBeVisible();
    await element(close(standIn)).toHaveCount(0);
    await element(add).toHaveCount(0);
  } finally { done.resolve(); }
  await element(close("Minji Kim")).toBeVisible();
  await element(add).toBeVisible();
  expect(await close("Minji Kim").boundingBox()).toEqual(accountCloseBox);
  expect(await add.boundingBox()).toEqual(addBox);

  // A refused record never names its tab, so both come back once the screen stops reading.
  await page.evaluate(() => localStorage.clear());
  await openPhoneShell("LINKED", { width: 1440, refused: "/api/v1/employees/p1" });
  await page.getByRole("button", { name: "go-person", exact: true }).click();
  await element(close(standIn)).toBeVisible();
  await element(add).toBeVisible();
});

test("on a desktop My desk is the one current link on an employee's own pages", async () => {
  const current = () => menu().locator('a[aria-current="page"]');
  await openPhoneShell("LINKED", { width: 1440 });
  // Each page waits for its own screen, so a check never passes on the page before it.
  for (const [href, screen] of [[undefined, "Account"], ["/leave", "Leave"], ["/payslips", "Payslips"], ["/me/attendance", "MyAttendance"], ["/account/privacy", "Privacy"]] as const) {
    if (href) await page.getByRole("button", { name: `go-${href}`, exact: true }).click();
    await page.locator(`[data-phone-screen="${screen}"]`).waitFor();
    await element(current(), href).toHaveCount(1);
    await element(current(), href).toHaveAttribute("href", "/me/desk");
  }
});

// Its own test: each shell mount takes seconds on a loaded runner, and one test per mount keeps each inside the timeout.
test("on a desktop an account with no employee record lights no menu link", async () => {
  const current = () => menu().locator('a[aria-current="page"]');
  await openPhoneShell("UNLINKED", { width: 1440 });
  await element(menu().getByRole("link").first()).toBeVisible();
  await element(current()).toHaveCount(0);
});

// Somebody may be typing when the line goes or a part of the page stays missing: the notice takes the status bar's room, never the page's.
test("on a desktop a lost line is said over the status bar, and neither the page nor any chrome moves", async () => {
  await openPhoneShell("LINKED", { width: 768 });
  const says = page.getByRole("region", { name: t("live.noticesLabel"), exact: true }).getByRole("status");
  await page.locator("[data-workspace-tab]").first().waitFor();
  const bar = page.getByRole("contentinfo", { name: t("shell.status.label"), exact: true });
  await element(bar).toBeVisible();
  await settleFonts(page);
  const [chrome, frame, room] = [await chromePlaces(), await pageFrame(page), await bar.boundingBox()];
  try {
    await page.context().setOffline(true);
    await element(says).toContainText(t("common.read.offline"));
    await frames(page);
    expect(await pageFrame(page)).toEqual(frame);
    expect(await chromePlaces()).toEqual(chrome);
    expect(await says.boundingBox()).toEqual(room);
    // It lies on top of the bar, not under it.
    expect(await says.evaluate(el => { const r = el.getBoundingClientRect(); return el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); })).toBe(true);
  } finally { await page.context().setOffline(false); }
  await element(says).toHaveCount(0);
  expect(await pageFrame(page)).toEqual(frame);
});
