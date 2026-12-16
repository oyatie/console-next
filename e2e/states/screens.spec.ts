// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page, type TestInfo } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { failure, id, LONG_NAME } from "../mock/fixtures";
import { mockScreen } from "../mock/screen";
import { faultAttempts } from "./fault-clock";
import { screens, type State } from "./registry";

test.beforeAll(() => loadCatalog("ko"));

type Screen = (typeof screens)[number];
const homePinned = (screen: Screen, state: State) => screen.key === "home" && ["populated", "long", "large"].includes(state);

for (const screen of screens) for (const state of Object.keys(screen.states) as State[]) for (const width of [1440, 390]) {
  test(`${screen.key}: ${state} at ${width}px @ui-state`, check(screen, state, width));
}
for (const screen of screens) for (const state of Object.keys(screen.states) as State[]) {
  if (homePinned(screen, state)) test(`${screen.key}: ${state} at 1440px in console @ui-state`, check(screen, state, 1440, true));
}

function check(screen: Screen, state: State, width: number, pinHome = false) {
  return async ({ page }: { page: Page }, info: TestInfo) => {
    await page.setViewportSize({ width, height: 900 });
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));
    const fixture = await mockScreen(page, screen, state);
    let observed = false;
    try {
      let attempts = 0;
      // Every later page of the read, from the first draw on: a list reads ahead in idle moments as well as on scroll.
      const pages: URLSearchParams[] = [];
      page.on("request", request => {
        const url = new URL(request.url());
        if (url.pathname !== screen.read) return;
        attempts++;
        if (url.searchParams.has("cursor") || url.searchParams.has("offset")) pages.push(url.searchParams);
      });
      const requested = page.waitForRequest(request => new URL(request.url()).pathname === screen.read);
      await page.goto(screen.path);
      await requested;
      const main = page.getByRole("main");
      if (state === "loading") {
        await expect(main.locator('[aria-busy="true"]').last()).toBeVisible();
        await expect(main.locator("[data-read-layout]").last()).toBeVisible();
        await expect(main.getByText(t("home.noWork.title"), { exact: true })).toHaveCount(0);
        await expect(main.locator("#first-run, #first-run-title")).toHaveCount(0);
      } else if (state === "failed") {
        await expect(main.getByText("불러오지 못했습니다", { exact: true }).first()).toBeVisible();
        await expect(main.getByRole("button", { name: "다시 불러오기", exact: true }).first()).toBeVisible();
        await expect(main.getByText(fixture.operationId, { exact: true }).first()).toBeVisible();
        expect(attempts).toBe(faultAttempts);
      } else if (state === "refused") {
        const refusal = main.getByRole("region", { name: "이 화면에 접근 권한이 없습니다" });
        await expect(refusal).toBeVisible();
        await expect(refusal).toContainText("김권한담당");
        await expect(refusal.getByRole("button", { name: t("common.denied.request"), exact: true })).toBeVisible();
      } else if (state === "empty") {
        await expect(screen.key === "home" ? main.getByText(t("home.noWork.title"), { exact: true }) : main.locator(screen.key === "people" ? "#first-run" : "#first-run-title")).toBeVisible();
      } else {
        await expect(main.locator('[aria-busy="true"]')).toHaveCount(0);
        if (screen.key === "home" && pinHome) {
          // Console's home work list draws ten rows before its more button.
          const list = main.getByRole("grid", { name: t("home.inbox.title"), exact: true });
          const rows = list.locator("[data-id]");
          await expect(rows).toHaveCount(Math.min(fixture.count, 10));
          await expect(rows.first()).toContainText(state === "long" ? LONG_NAME : "검증직원 1");
        } else if (screen.key === "people") {
          await expect(main.getByText("UI-0001", { exact: true })).toBeVisible();
          if (state === "long") await expect(main.getByText(LONG_NAME, { exact: true }).first()).toBeVisible();
          if (state === "large") {
            const table = main.getByRole("grid");
            // Scrolled to its end until the last person is drawn: each later page by the previous page's cursor, never an offset.
            await expect.poll(async () => {
              await table.evaluate(el => { el.scrollTop = el.scrollHeight; });
              return table.getByText("UI-2000", { exact: true }).isVisible();
            }, { timeout: 30_000 }).toBe(true);
            const cursors = Array.from({ length: fixture.count / 100 - 1 }, (_, i) => id(199 + i * 100));
            expect(pages.every(query => !query.has("offset"))).toBe(true);
            expect([...new Set(pages.map(query => query.get("cursor")))].sort()).toEqual(cursors.sort());
            expect(await table.getByRole("row").count()).toBeLessThan(100);
          }
        } else if (screen.key === "org") {
          // Console lists the units at phone width.
          if (width === 1440) await expect(main.getByRole("tree", { name: t("structure.chart.treeLabel", { name: t("structure.root.word") }), exact: true })).toBeVisible();
          await expect(main.getByRole("treeitem").or(main.getByRole("row")).filter({ hasText: state === "long" ? LONG_NAME : "검증법인" }).first()).toBeVisible();
        }
      }
      if (screen.key === "org") await main.getByRole("group", { name: "보기", exact: true }).getByRole("button", { name: "조직도", exact: true }).click({ trial: true });
      await fits(page, `${screen.key}/${state}/${width}`);
      await expectAxe(page, `${screen.key}/${state}/${width}`);
      expect(errors).toEqual([]);
      expect(fixture.unexpected, "add every supporting API read to the typed fixture").toEqual([]);
      observed = true;
    } finally {
      try {
        if (["loading", "failed", "empty", "refused"].includes(state)) {
          const observation = await page.evaluate(raw => {
            const main = document.querySelector("main");
            const references = main?.querySelectorAll("[data-support-reference]");
            return {
              support_ref: references?.length === 1 ? references[0]!.getAttribute("data-support-reference") : null,
              reference_count: references?.length ?? 0,
              raw_server_text: main?.textContent?.includes(raw) ?? false,
              floorplan: main?.getAttribute("data-floorplan") ?? main?.querySelector("[data-floorplan]")?.getAttribute("data-floorplan") ?? null,
            };
          }, failure("service_unavailable").error.message);
          await info.attach("screen-state", { contentType: "application/json", body: Buffer.from(JSON.stringify({
            ...observation, route: screen.path, state, width, status: observed ? "pass" : "unknown",
          })) });
        }
      } finally {
        await page.close();
        fixture.release();
      }
    }
  };
}
