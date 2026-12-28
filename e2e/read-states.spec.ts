// SPDX-License-Identifier: LicenseRef-Proprietary
import { expectSignedIn, shell, shellSelectors } from "./shell";
import { randomUUID } from "node:crypto";
import { expect, test, type Page } from "@playwright/test";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { ko } from "../packages/i18n/src/catalogs/ko";
import { expectAccessible } from "./a11y";
import { todayKst } from "../apps/web/src/lib/pure/today";
import { go, routeReady, vendorPage, gotoAndWait } from "./flows";
import { expectStable } from "./stability";
import { setupCompany, startOperations, tenantBeforeSetup } from "./setup-flows";
import { registerCommit } from "./helpers/register";
import { expectHeldReadLayout } from "./helpers/read";

const record = randomUUID();
const routes = [
  { path: "/", read: "/api/v1/me/action-inbox" },
  ...["/org/entities", "/org/entities/new"].map(path => ({ path, read: "/api/v1/legal-entities" })),
  { path: `/org/entities/${record}`, read: `/api/v1/legal-entities/${record}` },
  ...["wp-create", "wp-edit", "wp-close", "wp-move"].map(act => ({ path: `/org?act=${act}`, read: "/api/v1/org-structure" })),
  { path: "/people", read: "/api/v1/employees" },
  { path: "/people?view=accounts", read: "/api/v1/directory/people" },
  { path: "/people/import", read: "/api/v1/access/me" },
  { path: "/people/job-titles", read: "/api/v1/job-titles" },
  { path: "/people/unplaced", read: "/api/v1/employees/import/unplaced" },
  ...["/org/paste", "/org/import"].map(path => ({ path, read: "/api/v1/org-structure" })),
  { path: `/people/${record}?act=menu`, read: `/api/v1/employees/${record}` },
  { path: `/people/exits/${record}`, read: `/api/v1/hr/exit-cases/${record}` },
  { path: `/org/changes/${record}`, read: `/api/v1/org-changes/${record}` },
  { path: `/people/notices/${record}`, read: `/api/v1/appointment-notices/${record}` },
  { path: `/access/roles/${record}`, read: `/api/v1/access/roles/${record}` },
  { path: `/access/people/${record}`, read: `/api/v1/access/people/${record}` },
  { path: `/people/${record}/identifiers`, read: `/api/v1/employees/${record}` },
  { path: "/attendance", read: "/api/v1/attendance/month" },
  { path: "/statutory", read: "/api/v1/statutory/workplaces" },
  ...["/people/grid", "/people/bulk", "/people/renew"].map(path => ({ path, read: "/api/v1/org-units" })),
  { path: "/people/numbering", read: "/api/v1/employee-number-rules" },
  { path: "/access/roles/new", read: "/api/v1/access/catalog" },
  { path: "/access/grants/bulk", read: "/api/v1/access/roles" },
  { path: "/platform", read: "/api/platform/orgs" },
];
const details = routes.filter(({ path }) => path.includes(record));
const reference = "state-regression-reference";
const failure = (status: number) => ({ status, json: { error: { code: status === 403 ? "forbidden" : status === 404 ? "not_found" : "service_unavailable", message: "읽기 요청을 처리하지 못했습니다.", operation_id: reference } } });

test.describe("one state contract across console routes", () => {
  test.describe.configure({ mode: "default" });
  let admin: Page;
  let exec: Page;
  let operator: Page;
  const context = (path: string) => path === "/platform" ? operator.context() : admin.context();
  test.beforeAll(async ({ browser }) => {
    ({ admin, exec } = await tenantBeforeSetup(browser, `readstates-${test.info().workerIndex}`, "상태 확인", false, "none"));
    operator = await vendorPage(browser);
  });
  // The vendor page is shared by the worker's other specs.
  test.afterAll(async () => { await Promise.all([admin?.context().close(), exec?.context().close()]); });

  // A face never swaps after the first draw (every face is font-display: optional and the fallback flag is only ever set),
  // which the font policy's own tests hold; this journey judges the name as drawn.
  for (const width of [1440, 390]) test(`account name leaves the top-bar controls clear at ${width}px`, async () => {
    const page = await admin.context().newPage();
    await page.setViewportSize({ width, height: 900 });
    try {
      await page.goto("/attendance");
      await routeReady(page);
      await page.evaluate(() => document.fonts.ready.then(() => undefined));
      if (width === 390) {
        // On a phone the name may shorten, but it never draws over the controls beside it.
        const overlaps = await shell(page).banner.evaluate((top, accountText) => {
          const name = top.querySelector<HTMLElement>(accountText)!.getBoundingClientRect();
          return [...top.querySelectorAll<HTMLElement>("button, a, select")]
            .filter(control => !control.contains(top.querySelector(accountText)))
            .map(control => control.getBoundingClientRect())
            .filter(r => r.width > 0 && r.left < name.right && name.left < r.right && r.top < name.bottom && name.top < r.bottom).length;
        }, shellSelectors().accountText);
        expect(overlaps).toBe(0);
      }
      if (width === 1440) {
        // The reserved slot is a minimum, never a cap: the account name is shown whole.
        expect(await shell(page).accountText.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
        const name = shell(page).account;
        const wide = await name.boundingBox();
        await page.setViewportSize({ width: 1280, height: 900 });
        expect((await name.boundingBox())!.width).toBe(wide!.width);
      }
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(page.viewportSize()!.width);
    } finally { await page.close(); }
  });

  for (const width of [1440, 390]) for (const path of ["/org/entities/new", "/people/new"]) {
    test(`${path}: first-visit setup band leaves creation controls clear at ${width}px`, async () => {
      const page = await admin.context().newPage();
      await page.setViewportSize({ width, height: 900 });
      await page.addInitScript(() => {
        for (const key of Object.keys(localStorage)) if (key.startsWith("console.phase.")) localStorage.removeItem(key);
      });
      try {
        await page.goto(path);
        await routeReady(page);
        await expect(page.getByText("설정 단계 · 운영 시작 전", { exact: true })).toHaveCount(0);
        expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
        const commit = path === "/org/entities/new" ? page.getByRole("button", { name: "다음", exact: true }) : await registerCommit(page);
        await expect(commit).toBeInViewport();
        expect(await commit.evaluate(button => {
          const rect = button.getBoundingClientRect();
          return button.contains(document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2));
        })).toBe(true);
      } finally { await page.close(); }
    });
  }

  // `phase` also holds the shell's phase read (/access/me), as a loaded server answers it late.
  const heldReads = (path: string, read: string, phase = false) => async () => {
    const page = await context(path).newPage();
    let held = true;
    let release!: () => void;
    const wait = new Promise<void>(resolve => { release = resolve; });
    await page.route("**/api/**", async route => {
      const { pathname } = new URL(route.request().url());
      if (phase && pathname === "/api/v1/access/me" && held) await wait;
      if (route.request().method() !== "GET" || pathname !== read) return route.continue();
      if (held) await wait;
      await route.fulfill(failure(503));
    });
    try {
      // A fresh tab must restore its session before issuing the protected read. Time the
      // loading UI from that read, holding its answer until the shell and skeleton are visible.
      await Promise.all([
        page.waitForRequest(request => request.method() === "GET" && new URL(request.url()).pathname === read),
        page.goto(path),
      ]);
      await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible({ timeout: 1500 });
      await expectHeldReadLayout(page.getByRole("main"));
      held = false;
      release();
      await expect(page.getByRole("main").getByText("불러오지 못했습니다", { exact: true }).first()).toBeVisible({ timeout: 15_000 });
      await expect(page.getByRole("main").getByRole("button", { name: "다시 불러오기", exact: true }).first()).toBeVisible();
      await expect(page.getByRole("main").getByText(reference, { exact: true }).first()).toBeVisible();
      await expect(page.getByText("화면을 표시하지 못했습니다", { exact: true })).toHaveCount(0);
      await expectAccessible(page, `${path} read failure`);
    } finally {
      held = false;
      release();
      await page.unrouteAll({ behavior: "wait" });
      await page.close();
    }
  };
  test(`/people/$id?act=menu: a phase read slower than the loading window keeps a loading state in sight`, heldReads(`/people/${record}?act=menu`, `/api/v1/employees/${record}`, true));

  for (const { path, read } of routes) {
    test(`${path.replaceAll(record, "$id")}: held reads and 503 keep the shell, with a retry and reference`, heldReads(path, read));

    test(`${path.replaceAll(record, "$id")}: a failed cold refresh stays inside the shell and recovers`, async () => {
      const page = await context(path).newPage();
      const protectedReads: string[] = [];
      page.on("request", request => {
        const path = new URL(request.url()).pathname;
        if (["/api/v1/me/authz", "/api/v1/support-sessions/active"].includes(path)) protectedReads.push(path);
      });
      let recovering = false;
      let release!: () => void;
      const retryClicked = new Promise<void>(resolve => { release = resolve; });
      await page.route("**/api/v1/auth/token/refresh", async route => {
        if (!recovering) return route.fulfill(failure(503));
        await retryClicked;
        return route.continue();
      });
      const failedRefresh = page.waitForResponse(response => new URL(response.url()).pathname === "/api/v1/auth/token/refresh" && response.status() === 503);
      await page.goto(path);
      await (await failedRefresh).finished();
      await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible({ timeout: 1500 });
      await expect(page.getByRole("main").getByText("불러오지 못했습니다", { exact: true })).toBeVisible();
      await expect(page.getByText("화면을 표시하지 못했습니다", { exact: true })).toHaveCount(0);
      expect(protectedReads).toEqual([]);
      const restored = page.waitForResponse(response => new URL(response.url()).pathname === "/api/v1/auth/token/refresh" && response.status() === 200);
      recovering = true;
      try {
        await page.getByRole("main").getByRole("button", { name: "다시 불러오기", exact: true }).click();
      } finally {
        release();
      }
      await restored;
      await expect(page.getByRole("main").getByText("불러오지 못했습니다", { exact: true })).toHaveCount(0);
      await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible();
      await expectSignedIn(page);
      await expect(page.getByRole("main").locator('[aria-busy="true"]')).toHaveCount(0, { timeout: 15_000 });
      await page.close();
    });
  }

  for (const { path, read } of details) test(`${path.replaceAll(record, "$id")}: an unknown id is not a load failure`, async () => {
    const page = await context(path).newPage();
    // Keep shared references and grants real; only this record's read is missing.
    await page.route("**/api/**", route => route.request().method() === "GET" && new URL(route.request().url()).pathname === read ? route.fulfill(failure(404)) : route.continue());
    await gotoAndWait(page, path);
    await expect(page.getByRole("main").getByText("기록을 찾을 수 없습니다", { exact: true }).first()).toBeVisible();
    const list = path.startsWith("/org/entities") ? "/org/entities" : path.startsWith("/org/changes") ? "/org/changes" : path.startsWith("/people/exits") ? "/people/exits" : path.startsWith("/people/notices") ? "/people/notices" : path.startsWith("/access/roles") ? "/access/roles" : path.startsWith("/access/people") ? "/access/grants" : "/people";
    await expect(page.getByRole("main").locator(`a[href="${list}"]`).first()).toBeVisible();
    await expect(page.getByRole("main").getByText("불러오지 못했습니다", { exact: true })).toHaveCount(0);
    await page.close();
  });

  for (const { path, read } of routes.filter(route => route.path !== "/")) test(`${path.replaceAll(record, "$id")}: a refusal names who can grant access`, async () => {
    const page = await context(path).newPage();
    await page.route("**/api/**", route => route.request().method() === "GET" && new URL(route.request().url()).pathname === read ? route.fulfill(failure(403)) : route.continue());
    await gotoAndWait(page, path);
    const main = page.getByRole("main");
    await expect(main.getByRole("region", { name: "이 화면에 접근 권한이 없습니다" })).toBeVisible();
    await expect(main.locator("form")).toHaveCount(0);
    await expect(main.getByRole("tablist")).toHaveCount(0);
    await expect(main.getByText("forbidden", { exact: true })).toBeHidden();
    await expect(main.getByText("이유 보기", { exact: true })).toBeVisible();
    await expect(main.getByRole("link", { name: "내 권한 보기", exact: true })).toHaveCount(0);
    await main.getByText("이유 보기", { exact: true }).click();
    await expect(main.getByText("forbidden", { exact: true })).toBeVisible();
    await expect(main.getByText(reference, { exact: true })).toBeVisible();
    const request = main.getByRole("button", { name: "권한 요청", exact: true });
    if (path === "/platform") {
      // An operator holds no tenant grants, so there are none to list or request.
      await expect(request).toHaveCount(0);
      await expect(main.getByText(bootKo["common.denied.granters.unavailable"])).toHaveCount(0);
    } else {
      await expect(request).toBeVisible();
      await expect(main.getByText("권한을 부여할 수 있는 담당자").first()).toBeVisible();
    }
    await expect(page.getByText("일치하는 계정이 없습니다", { exact: true })).toHaveCount(0);
    await page.close();
  });

  for (const path of ["/", "/people", "/attendance", "/people/import", "/org/entities/new", "/access/roles/new", "/access/grants/bulk", "/people/grid", "/people/bulk", "/people/renew", "/people/numbering", "/org/paste", "/org/import", "/platform"]) test(`${path.replaceAll(record, "$id")}: a real account with no grant sees its honest state`, async () => {
    await go(exec, path);
    if (path === "/") {
      await expect(exec.getByText("이 계정으로 처리할 업무가 없습니다", { exact: true })).toBeVisible();
      await expect(exec.getByRole("region", { name: "이 화면에 접근 권한이 없습니다" })).toHaveCount(0);
    } else if (path === "/platform") {
      await expect(exec.getByRole("heading", { name: "페이지를 찾을 수 없습니다", exact: true })).toBeVisible();
    } else await expect(exec.getByRole("region", { name: "이 화면에 접근 권한이 없습니다" })).toBeVisible();
    await expect(exec.getByText("일치하는 계정이 없습니다", { exact: true })).toHaveCount(0);
  });

  test("offline keeps a loaded region visibly marked", async () => {
    const page = await admin.context().newPage();
    await go(page, "/people/job-titles");
    await expect(page.getByRole("heading", { name: "직급·직위·직책" })).toBeVisible();
    await admin.context().setOffline(true);
    try {
      await expect(page.getByText(/오프라인/).first()).toBeVisible();
      await expect(page.getByRole("heading", { name: "직급·직위·직책" })).toBeVisible();
      await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible();
    } finally { await admin.context().setOffline(false); await page.close(); }
  });

  test("an unrelated held checklist leaves people usable", async () => {
    await go(admin, "/people");
    const page = await admin.context().newPage();
    await page.route("**/api/v1/onboarding/checklist", () => {});
    await page.goto("/people");
    await expect(page.getByRole("heading", { name: ko["roster.head.title"], exact: true }).first()).toBeVisible();
    await page.close();
  });

  test("unpublished consent sends the account to actionable setup", async () => {
    const page = await admin.context().newPage();
    await page.addInitScript(() => {
      const fetch = window.fetch;
      window.fetch = async (...args) => {
        const response = await fetch(...args);
        if (new URL(response.url).pathname !== "/api/v1/auth/token/refresh" || !response.ok) return response;
        return new Response(JSON.stringify({ ...await response.json(), privacy_consent_accepted: false }), { status: response.status, headers: response.headers });
      };
    });
    await page.route("**/api/v1/onboarding/terms", route => route.fulfill({ status: 409, json: { error: { code: "terms_not_published", message: "unpublished" } } }));
    try {
      await gotoAndWait(page, "/people");
      await expect(page).toHaveURL(/\/setup-passkey$/);
      await expect(page.getByRole("button", { name: "로그아웃", exact: true })).toBeVisible();
    } finally { await page.close(); }
  });
  for (const status of [500, 503]) test(`Home keeps setup when /me/authz answers ${status}`, async () => {
    const page = await admin.context().newPage();
    await page.route("**/api/v1/me/authz", route => route.fulfill(failure(status)));
    try {
      // Timed from the permission read, as the other rows time from their reads: the session's cold restore comes first.
      const asked = page.waitForRequest("**/api/v1/me/authz");
      await page.goto("/");
      await asked;
      await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible({ timeout: 1500 });
      const setup = page.getByRole("region", { name: "운영 준비", exact: true });
      await expect(setup).toBeVisible();
      await expect(setup.getByRole("link", { name: "법인 등록", exact: true }).first()).toBeVisible();
      await expect(page.getByText("처리하거나 확인할 일이 없습니다", { exact: true })).toHaveCount(0);
      await expectAccessible(page, `Home setup with authz ${status}`);
    } finally { await page.close(); }
  });

  test("Home keeps a setup skeleton while /me/authz is pending, then shows setup", async () => {
    const page = await admin.context().newPage();
    let release!: () => void;
    const wait = new Promise<void>(resolve => { release = resolve; });
    await page.route("**/api/v1/me/authz", async route => { await wait; await route.continue(); });
    try {
      const asked = page.waitForRequest("**/api/v1/me/authz");
      await page.goto("/");
      await asked;
      await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible({ timeout: 1500 });
      await expect(page.getByRole("main").locator('[aria-busy="true"]').first()).toBeVisible({ timeout: 1500 });
      await expect(page.getByText("처리하거나 확인할 일이 없습니다", { exact: true })).toHaveCount(0);
      await expect(page.getByText("이 계정으로 처리할 업무가 없습니다", { exact: true })).toHaveCount(0);
      release();
      await expect(page.getByRole("region", { name: "운영 준비", exact: true })).toBeVisible();
      await expect(page.getByRole("main").locator('[aria-busy="true"]')).toHaveCount(0);
      await expectAccessible(page, "Home setup after pending authz");
    } finally {
      release();
      await page.unrouteAll({ behavior: "wait" });
      await page.close();
    }
  });

  test("Home draws the main menu while the reader's own read is out, and nothing in the bar moves when it lands", async () => {
    const page = await admin.context().newPage();
    await page.setViewportSize({ width: 1440, height: 900 });
    let release!: () => void;
    const wait = new Promise<void>(resolve => { release = resolve; });
    await page.route("**/api/v1/users/me", async route => { await wait; await route.continue(); });
    // Where each part of the bar sits, by its look: a part drawn while the read is out stays where it was.
    const places = () => shell(page).banner.evaluate(bar => Object.fromEntries([...bar.children]
      .map(el => [el.className || el.tagName, el.getBoundingClientRect()] as const).filter(([, r]) => r.width > 0)
      .map(([key, r]) => [key, `${Math.round(r.x)},${Math.round(r.y)}`])));
    try {
      const asked = page.waitForRequest("**/api/v1/users/me");
      await page.goto("/");
      await asked;
      await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible({ timeout: 1500 });
      // A returning reader's bar names the tenant it remembers, setup badge included, and their account.
      await expect(shell(page).banner.getByRole("link", { name: /^상태 확인/ })).toBeVisible();
      await expect(shell(page).account).toBeVisible();
      const before = await places();
      release();
      await expect(page.getByRole("navigation", { name: "주 메뉴" }).getByRole("link").first()).toBeVisible();
      await expect(shell(page).search).toBeVisible();
      const after = await places();
      expect(Object.fromEntries(Object.keys(before).map(key => [key, after[key] ?? "gone"]))).toEqual(before);
      await routeReady(page);
      await expectStable(page, "Home: the reader's own read after the bar");
    } finally {
      release();
      await page.unrouteAll({ behavior: "wait" });
      await page.close();
    }
  });

  test("Home says a grantless account has no work in setup, and shows only its own passkey task once live", async () => {
    test.setTimeout(300_000);
    const checklistReads: string[] = [];
    const collect = (request: import("@playwright/test").Request) => {
      if (new URL(request.url()).pathname === "/api/v1/onboarding/checklist") checklistReads.push(request.url());
    };
    exec.on("request", collect);
    try {
      for (const phase of ["setup", "live"]) {
        if (phase === "live") {
          await setupCompany(admin, "상태 확인 법인");
          await startOperations(admin);
          // The open tab still holds the setup answers: a live account's Home is what a fresh visit reads.
          await exec.reload();
        }
        await go(exec, "/");
        // A second passkey is asked for after go-live only, and beside a task of its own the account is not told it has none.
        const noWork = exec.getByText(ko["home.noWork.title"], { exact: true });
        const passkey = exec.getByRole("button", { name: ko["account.passkey.add"], exact: true });
        await expect(phase === "live" ? passkey : noWork).toBeVisible();
        await expect(phase === "live" ? noWork : passkey).toHaveCount(0);
        await expect(exec.getByRole("region", { name: "이 화면에 접근 권한이 없습니다" })).toHaveCount(0);
        await expect(exec.getByRole("navigation", { name: "주 메뉴" })).toBeVisible();
        expect(checklistReads).toEqual([]);
        await expectAccessible(exec, `Home without grants: ${phase}`);
      }
    } finally { exec.off("request", collect); }
  });

});

test.describe("cold-load layout stability", () => {
  test.describe.configure({ mode: "default" });
  let admin: Page;
  let entityPath: string;
  let remembered: [string, string][];
  test.beforeAll(async ({ browser }) => {
    test.setTimeout(300_000);
    const tenant = await tenantBeforeSetup(browser, `coldstate-${test.info().workerIndex}`, "화면 안정성", false, "none");
    admin = tenant.admin;
    await tenant.exec.context().close();
    await setupCompany(admin, "화면 안정성 법인");
    entityPath = new URL(admin.url()).pathname;
    await startOperations(admin);
    remembered = await admin.evaluate(() => Object.entries(localStorage).filter(([key]) => key.startsWith("console.phase.")));
  });
  test.afterAll(async () => { await admin?.context().close(); });

  for (const path of ["/", "/people", "/people/job-titles", "/org/entities/$id"]) {
    for (const storage of ["last answer", "empty", "blocked"]) test(`${path}: cold restore with ${storage} keeps CLS within 0.02`, async () => {
      const page = await admin.context().newPage();
      await page.addInitScript(({ mode, remembered }) => {
        for (const key of Object.keys(localStorage)) if (key.startsWith("console.phase.")) localStorage.removeItem(key);
        if (mode === "last answer") for (const [key, value] of remembered) localStorage.setItem(key, value);
        if (mode === "blocked") Object.defineProperty(window, "localStorage", { get: () => { throw new Error("blocked storage"); } });
      }, { mode: storage, remembered });
      await page.setViewportSize({ width: 1440, height: 900 });
      for (const read of ["onboarding/checklist", "support-sessions/active"]) await page.route(`**/api/v1/${read}`, async route => {
        const response = await route.fetch();
        await new Promise(resolve => setTimeout(resolve, 600));
        await route.fulfill({ response });
      });
      const restored = page.waitForResponse(response => new URL(response.url()).pathname === "/api/v1/auth/token/refresh" && response.ok());
      const checklist = page.waitForResponse("**/api/v1/onboarding/checklist");
      try {
        await page.goto(path === "/org/entities/$id" ? entityPath : path);
        await Promise.all([restored, checklist]);
        await routeReady(page);
        await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible();
        await expect(page.getByRole("main").getByRole("heading", { level: 1 }).first()).toBeVisible();
        await expectStable(page, `${path}: cold restore (${storage})`);
      } finally {
        await page.unrouteAll({ behavior: "wait" });
        await page.close();
      }
    });
  }

  // The checklist answers after the hold's deadline drew the record without its receipt, as on a loaded machine.
  test("/org/entities/$id: a receipt read answering after the deadline drew the record moves nothing", async () => {
    const page = await admin.context().newPage();
    await page.addInitScript(() => { for (const key of Object.keys(localStorage)) if (key.startsWith("console.phase.")) localStorage.removeItem(key); });
    await page.setViewportSize({ width: 1440, height: 900 });
    let release!: () => void;
    const held = new Promise<void>(resolve => { release = resolve; });
    await page.route("**/api/v1/onboarding/checklist", async route => {
      const response = await route.fetch();
      await held;
      await route.fulfill({ response });
    });
    const receipt = page.getByRole("main").locator("header [data-phase-band]");
    try {
      const asked = page.waitForRequest("**/api/v1/onboarding/checklist");
      await page.goto(entityPath);
      // The page holds the record two seconds for this answer; the app's own start comes before that.
      await asked;
      // The record is drawn (its readiness mark waits for every read, the held one too).
      const tabs = page.getByRole("main").getByRole("tablist", { name: ko["entityRecord.tabs"], exact: true });
      await expect(tabs).toBeVisible();
      const before = await tabs.boundingBox();
      const answered = page.waitForResponse("**/api/v1/onboarding/checklist");
      release();
      await (await answered).finished();
      await routeReady(page);
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      // Firefox records no layout shifts, so the tabs' own box is the check there.
      expect(await tabs.boundingBox()).toEqual(before);
      await expect(receipt).toHaveCount(0);
      await expectStable(page, "/org/entities/$id: checklist after the record");
      // The next page draws the receipt with its head.
      await shell(page).navigation.locator('a[href="/people"]').click();
      await expect(page.getByRole("main").getByRole("heading", { name: ko["roster.head.title"], exact: true }).first()).toBeVisible();
      await expect(receipt.getByText(ko["setup.receipt.started.title"], { exact: true })).toBeVisible();
      await expectStable(page, "/people after a late checklist");
    } finally {
      release();
      await page.unrouteAll({ behavior: "wait" });
      await page.close();
    }
  });
});
