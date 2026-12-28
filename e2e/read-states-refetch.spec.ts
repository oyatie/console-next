// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Locator, type Page } from "@playwright/test";
import { randomUUID } from "node:crypto";
import type { components } from "@console/api/schema";
import { ko } from "../packages/i18n/src/catalogs/ko";
import { apiOf, bearerOf, stepUpAssertion } from "./helpers/api";
import { go, kstDate, registerEmployee, routeReady, gotoAndWait } from "./flows";
import { EXEC_NAME, SETUP_DEPARTMENT, setupCompany, tenantBeforeSetup } from "./setup-flows";
import { openAsOf } from "./dates";
import { expectHeldReadLayout } from "./helpers/read";

const cases = [
  { path: "/inbox", read: "/api/v1/me/action-inbox", button: /^요청한 일/ },
  { path: "/statutory?tab=register", read: "/api/v1/statutory/workplaces", date: true },
  { path: "/statutory", read: "/api/v1/statutory/insurance-filings", button: "처리 내역" },
  { path: "/statutory", read: "/api/v1/statutory/insurance-filings", search: "이름·사번 검색" },
  { path: "/statutory?tab=register&site=$site", read: "/api/v1/statutory/worker-register", date: true },
  // 8633bdf705 and a6e60f5a68 reserve the grid for a changed date or filter.
  { path: "/attendance?tab=day", read: "/api/v1/attendance/days", button: "이전 날", reserve: "grid" },
  { path: "/attendance?tab=day", read: "/api/v1/attendance/days", button: "확인 필요만", reserve: "grid" },
  { path: "/attendance?tab=month", read: "/api/v1/attendance/month", button: "이전 달" },
  { path: "/attendance?tab=schedule", read: "/api/v1/attendance/schedule/calendar", button: "이전 달" },
  { path: "/attendance?tab=schedule&view=holidays", read: "/api/v1/attendance/holidays", button: "이전 연도" },
  { path: "/attendance?tab=schedule&view=public", read: "/api/v1/attendance/holidays", button: "이전 연도" },
  { path: "/org/entities", read: "/api/v1/legal-entities", date: true },
  { path: "$entity", read: "$entityRead", date: true },
  { path: "/org", read: "/api/v1/org-structure", date: true },
  { path: "/org/changes", read: "/api/v1/org-changes", button: /^완료 / },
  { path: "/people", read: "/api/v1/employees", search: "이름 또는 사번" },
  { path: "/people?view=accounts", read: "/api/v1/directory/people", search: "계정 이름·사번 검색" },
  { path: "/people?view=accounts", read: "/api/v1/directory/people", button: "로그인 차단된 계정 포함" },
  { path: "/access/grants", read: "/api/v1/access/grants", select: "역할" },
  { path: "/people/exits", read: "/api/v1/hr/exit-cases", search: "이름 또는 사번" },
];

test.describe("read boundaries keep chrome, previous content and keyboard focus", () => {
  test.describe.configure({ mode: "default" });
  let admin: Page;
  let entity: string;
  let site: string;
  let role: { id: string; name_ko: string };
  let employee: string;
  let exit: string;
  let api: ReturnType<typeof apiOf>;
  test.beforeAll(async ({ browser }) => {
    test.setTimeout(300_000);
    const tenant = await tenantBeforeSetup(browser, `refetch-${test.info().workerIndex}`, "읽기 유지", false, "none");
    admin = tenant.admin;
    api = apiOf(admin, bearerOf(admin));
    await tenant.exec.context().close();
    await setupCompany(admin, "읽기 유지 법인");
    entity = new URL(admin.url()).pathname;
    await registerEmployee(admin, { name: "읽기 유지 직원", hired: kstDate(-30), unit: SETUP_DEPARTMENT });
    employee = new URL(admin.url()).pathname.split("/").pop()!;
    const workplaces = admin.waitForResponse(r => new URL(r.url()).pathname === "/api/v1/statutory/workplaces" && r.ok());
    await go(admin, "/statutory?tab=register");
    const sites = await (await workplaces).json();
    expect(sites.length).toBeGreaterThan(0);
    site = sites[0].id;
    const roles = admin.waitForResponse(r => new URL(r.url()).pathname === "/api/v1/access/roles" && r.ok());
    await go(admin, "/access/grants");
    await roles;
    const created = await api("/access/roles", "POST", { name_ko: "읽기 유지 역할", status: "ACTIVE", lines: [{ domain: "org", levels: ["view"] }] });
    expect(created.status()).toBe(201);
    role = await created.json();
    const listed = await api("/access/roles?status=ACTIVE");
    expect(listed.status()).toBe(200);
    expect(await listed.json()).toEqual(expect.arrayContaining([expect.objectContaining({ id: role.id, name_ko: role.name_ko })]));
    // 6aaa2db324 shows the role filter only when the grant list is non-empty.
    const accounts = await api("/users");
    expect(accounts.status()).toBe(200);
    const account = ((await accounts.json()).items as components["schemas"]["UserSummary"][]).find(user => user.display_name === EXEC_NAME);
    expect(account).toBeTruthy();
    const previewResponse = await api("/access/grants/preview", "POST", {
      operations: [{ op: "grant", account_id: account!.id, role_id: role.id, scope: { kind: "TENANT", include_descendants: true }, effective_in_setup: true }],
      reason_code: "PROMOTION_OR_REASSIGNMENT",
    } satisfies components["schemas"]["AccessGrantBatchRequest"]);
    expect(previewResponse.status(), await previewResponse.text()).toBe(200);
    const preview = await previewResponse.json() as components["schemas"]["AccessGrantPreview"];
    expect(preview.refused).toBe(0);
    const applied = await api("/access/grants/apply", "POST", { receipt_id: preview.receipt_id, step_up: await stepUpAssertion(admin, api) }, { "Idempotency-Key": randomUUID() });
    expect(applied.status(), await applied.text()).toBe(200);
    expect((await applied.json()).items).toEqual([expect.objectContaining({ account_id: account!.id, role_id: role.id, enforcement: "ENFORCED" })]);
  });
  test.afterAll(async () => { await admin?.context().close(); });

  for (const row of cases) {
    const resolve = (value: string) => value.replace("$entityRead", `/api/v1/legal-entities/${entity.split("/").pop()}`).replace("$entity", entity).replace("$site", site).replace("$role", role.id);
    const name = `${row.path} ${"date" in row ? "date" : "search" in row ? "search" : "select" in row ? row.select : row.button}`;
    // A record's first load also runs behind a late phase read (/access/me), as a loaded server answers it.
    for (const [first, phase] of [[true, false], [false, false], ...(row.path === "$entity" ? [[true, true]] : [])] as [boolean, boolean][]) test(`${name}: held ${first ? "first load" : "refetch"}${phase ? " behind a late phase read" : ""}`, async () => {
      const page = await admin.context().newPage();
      const read = resolve(row.read);
      let held = first;
      let release!: () => void;
      const wait = new Promise<void>(done => { release = done; });
      let requested = false;
      await page.route("**/api/**", async route => {
        if (phase && held && new URL(route.request().url()).pathname === "/api/v1/access/me") await wait;
        if (row.path === "/inbox" && !first && route.request().method() === "GET" && new URL(route.request().url()).pathname === "/api/v1/users/me") {
          const response = await route.fetch();
          const data = await response.json();
          return route.fulfill({ response, json: { ...data, tenant: { ...data.tenant, phase: "OPERATING" } } });
        }
        if (route.request().method() !== "GET" || new URL(route.request().url()).pathname !== read) return route.continue();
        if (held && (!("select" in row) || first || new URL(route.request().url()).searchParams.get("role_id") === role.id)) { requested = true; await wait; }
        if (row.path === "/inbox" && !first) {
          const response = await route.fetch();
          const data = await response.json();
          // Expose the real inbox's filter chrome even when this new tenant has no waiting work.
          return route.fulfill({ response, json: { ...data, setup: null, has_work: true, available_filters: ["turn", "waiting"] } });
        }
        await route.continue();
      });
      try {
        const [arrival] = await Promise.all([
          first
            ? page.waitForRequest(r => r.method() === "GET" && new URL(r.url()).pathname === read)
            : page.waitForResponse(r => r.request().method() === "GET" && new URL(r.url()).pathname === read && r.ok()),
          page.goto(resolve(row.path)),
        ]);
        const main = page.getByRole("main");
        await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible({ timeout: 1500 });
        if (first) {
          await expect.poll(() => requested).toBe(true);
          await expectHeldReadLayout(main);
          return;
        }
        if ("finished" in arrival) await arrival.finished();
        await routeReady(page);
        await expect(main.locator("[data-read-region]").last()).toBeAttached();
        await expect(main.locator('[aria-busy="true"]')).toHaveCount(0);
        const regions = await main.locator("[data-read-region]").elementHandles();
        const content = await Promise.all(regions.map(region => region.$(":scope > *")));
        const chrome = await main.locator('[role="tablist"]:visible, [role="toolbar"]:visible').elementHandles();
        const heading = main.getByRole("heading", { level: 1 }).first();
        const mountedHead = await heading.elementHandle();
        held = true;
        let control: Locator;
        // Where the person's pointer rests on the control as they start the read: the read leaves the control under it.
        const pointer = async () => { const box = (await control.boundingBox())!; return { x: box.x + box.width / 2, y: box.y + box.height / 2 }; };
        let at: { x: number; y: number };
        if ("date" in row) {
          const orgDate = row.path === "/org" || row.path === "/org/entities" || row.path === "$entity";
          control = orgDate ? main.getByRole("button", { name: /^기준일 · / }) : main.getByRole("button", { name: "달력 열기", exact: true }).first();
          at = await pointer();
          const field = (orgDate ? await openAsOf(page) : main).getByRole("textbox", { name: /^기준일/ });
          await field.fill(kstDate(-1));
          await field.press("Tab");
          if (orgDate) await expect(control.locator("time")).toHaveAttribute("datetime", kstDate(-1));
        } else if ("search" in row) {
          const field = main.getByRole("textbox", { name: row.search }).or(main.getByRole("searchbox", { name: row.search })).or(main.getByRole("combobox", { name: row.search }));
          control = field;
          at = await pointer();
          await field.fill("읽기 유지");
          await control.focus();
        } else if ("select" in row) {
          control = main.getByRole("button", { name: / 역할$/ });
          at = await pointer();
          await control.click();
          await page.getByRole("option", { name: role.name_ko, exact: true }).click();
        } else {
          const name = { name: row.button, exact: typeof row.button === "string" };
          control = main.getByRole("button", name).or(main.getByRole("link", name));
          at = await pointer();
          await control.focus();
        }
        const mountedControl = await control.elementHandle();
        if ("search" in row || "button" in row) await control.press("Enter");
        await expect.poll(() => requested).toBe(true);
        const reserve = "reserve" in row ? row.reserve : undefined;
        if (reserve) await expect(main.locator(`[data-read-layout="${reserve}"]`)).toBeVisible();
        else await expect(main.locator('[data-read-region][aria-busy="true"]').last()).toBeVisible();
        const index = reserve ? -1 : (await Promise.all(regions.map(region => region.evaluate(el => el instanceof Element && el.isConnected && el.getAttribute("aria-busy") === "true")))).findIndex(Boolean);
        if (!reserve) expect(index).toBeGreaterThanOrEqual(0);
        let intact = true;
        const started = Date.now();
        await expect.poll(async () => {
          intact &&= await control.count() === 1 && await mountedControl!.evaluate(el => el.isConnected && document.activeElement === el);
          intact &&= await mountedControl!.evaluate((el, { x, y }) => { const r = el.getBoundingClientRect(); return r.left <= x && x <= r.right && r.top <= y && y <= r.bottom; }, at);
          intact &&= await mountedHead!.evaluate(el => el.isConnected);
          for (const bar of chrome) intact &&= await bar.evaluate(el => el instanceof Element && el.isConnected && el.getClientRects().length > 0);
          if (reserve) {
            // The page-level region holds the head and toolbar and stays; the board region it reserved is gone.
            for (const region of regions) intact &&= await region.evaluate((el, head) => el.contains(head) ? el.isConnected : !el.isConnected, mountedHead!);
            intact &&= await main.locator(`[data-read-layout="${reserve}"]`).isVisible();
          } else {
            intact &&= await regions[index]!.evaluate(el => el.isConnected);
            if (content[index]) intact &&= await content[index]!.evaluate(el => el.isConnected);
            intact &&= await main.locator("[data-read-layout]").count() === 0;
          }
          return Date.now() - started;
        }, { intervals: [100, 200, 250] }).toBeGreaterThanOrEqual(1500);
        expect(intact).toBe(true);
        await expect(control).toBeFocused();
        if (reserve) {
          const refreshed = page.waitForResponse(r => r.request().method() === "GET" && new URL(r.url()).pathname === read);
          held = false; release();
          const response = await refreshed;
          expect(response.status(), await response.text()).toBe(200);
          await expect(main.locator('[aria-busy="true"]')).toHaveCount(0);
          await expect(main.locator("[data-read-layout]")).toHaveCount(0);
          await expect(main.locator("[data-read-region]")).toHaveCount(regions.length);
          // An empty region wrapper is not an answer: the released read must render content.
          await expect(main.locator("[data-read-region]").last().locator(":scope > *")).not.toHaveCount(0);
        }
      } finally {
        held = false; release();
        await page.unrouteAll({ behavior: "wait" });
        await page.close();
      }
    });
  }

  for (const tab of ["day", "month"]) for (const status of [403, 404]) test(`${tab}: ${status} scope refusal keeps the workplace recovery picker`, async () => {
    const page = await admin.context().newPage();
    const unknown = randomUUID();
    await page.route("**/api/v1/attendance/**", route => {
      const url = new URL(route.request().url());
      return url.searchParams.get("workplace_id") === unknown
        ? route.fulfill({ status, json: { error: { code: status === 403 ? "out_of_scope" : "not_found" } } })
        : route.continue();
    });
    try {
      await gotoAndWait(page, `/attendance?tab=${tab}&wp=${unknown}`);
      const main = page.getByRole("main");
      await expect(main.getByText(status === 403 ? "이 화면에 접근 권한이 없습니다" : "기록을 찾을 수 없습니다", { exact: true })).toBeVisible();
      // The picker names its pick, then its label; the pick is the workplace that cannot be read.
      const unit = ko["attendanceRecords.scope.label"];
      const picker = main.getByRole("button", { name: new RegExp(` ${unit}$`) });
      await expect(picker).toBeVisible();
      await expect(picker).toHaveAccessibleName(`${ko["attendanceRecords.scope.unavailable"]} ${unit}`);
      // The refused view's own controls are gone: no second picker in its head, and no stepper.
      await expect(picker).toHaveCount(1);
      const stepper = main.getByRole("button", { name: ko[tab === "day" ? "attendanceRecords.toolbar.prevDay" : "attendanceRecords.toolbar.prevMonth"], exact: true });
      await expect(stepper).toHaveCount(0);
      const recovered = page.waitForResponse(r => new URL(r.url()).pathname === `/api/v1/attendance/${tab === "day" ? "days" : "month"}` && !new URL(r.url()).searchParams.has("workplace_id") && r.ok());
      await picker.click();
      const [before, after] = ko["attendanceRecords.scope.all"].split("{count, number}").map(part => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
      await page.getByRole("option", { name: new RegExp(`^${before}\\d+${after}$`) }).click();
      await recovered;
      await expect(stepper).toBeVisible();
      await expect(main.getByText("이 화면에 접근 권한이 없습니다", { exact: true })).toHaveCount(0);
    } finally { await page.close(); }
  });

  for (const row of [
    { path: "/people?view=accounts", read: "/api/v1/directory/people" },
    { path: "/org/entities", read: "/api/v1/legal-entities" },
    { path: "/attendance?tab=day", read: "/api/v1/attendance/days" },
    { path: "/attendance?tab=month", read: "/api/v1/attendance/month" },
    { path: "/statutory?tab=register", read: "/api/v1/statutory/workplaces" },
    { path: "$entity", read: "$entityRead", record: true },
    { path: "/people/$employee/identifiers", read: "/api/v1/employees/$employee", record: true },
    { path: "/people/exits/$exit", read: "/api/v1/hr/exit-cases/$exit", record: true },
  ]) for (const status of "record" in row ? [403, 404] : [403]) test(`${row.path}: refetch into ${status} removes refused controls and record facts`, async () => {
    if (row.path.includes("$exit") && !exit) {
      const reported = await api("/hr/exit-cases", "POST", { employee_id: employee, effective_exit_date: kstDate(30), site_manager_note: "읽기 유지 확인" }, { "Idempotency-Key": randomUUID() });
      expect(reported.status()).toBe(201);
      exit = (await reported.json()).id;
    }
    const resolve = (value: string) => value.replace("$entityRead", `/api/v1/legal-entities/${entity.split("/").pop()}`).replace("$entity", entity).replace("$employee", employee).replace("$exit", exit);
    // The names and note this suite's records were made with.
    const facts = /읽기 유지 (직원|법인|확인)/;
    const page = await admin.context().newPage();
    const read = resolve(row.read);
    let refused = false;
    let release!: () => void;
    const reset = new Promise<void>(done => { release = done; });
    // A stream reset re-reads mounted queries through the production invalidation path.
    await page.route("**/api/v1/events", async route => { await reset; await route.fulfill({ contentType: "text/event-stream", body: "event: reset\ndata: {}\n\n" }); });
    await page.route("**/api/**", route => route.request().method() === "GET" && new URL(route.request().url()).pathname === read && refused ? route.fulfill({ status, json: { error: { code: status === 403 ? "forbidden" : "not_found", message: "lost" } } }) : route.fallback());
    try {
      const answered = page.waitForResponse(r => r.request().method() === "GET" && new URL(r.url()).pathname === read && r.ok());
      await page.goto(resolve(row.path));
      await (await answered).finished();
      await routeReady(page);
      const main = page.getByRole("main");
      await expect(main.locator("[data-read-region]").last()).toBeAttached();
      const head = main.getByRole("heading", { level: 1 }).first();
      await expect(head).toBeVisible();
      const recordHead = (await head.textContent())!;
      if ("record" in row) {
        expect(await main.locator("a[href]").count()).toBeGreaterThan(0);
        await expect(main.getByText(facts)).not.toHaveCount(0);
      }
      refused = true;
      release();
      // The exit case holds other people's changes behind its notice: the reset is offered there, the record stays as
      // drawn until the reader asks, and their press is the re-read.
      if (row.path.includes("$exit")) {
        const notice = main.getByRole("button", { name: ko["exit.changed"], exact: true });
        await expect(notice).toBeVisible({ timeout: 15_000 });
        await expect(main.getByText(facts)).not.toHaveCount(0);
        await notice.click();
      }
      if (status === 403) await expect(main.getByRole("region", { name: "이 화면에 접근 권한이 없습니다" })).toBeVisible({ timeout: 15_000 });
      else await expect(main.getByText("기록을 찾을 수 없습니다", { exact: true })).toBeVisible({ timeout: 15_000 });
      await expect(main.locator("form")).toHaveCount(0);
      if (row.path === "/people?view=accounts") {
        await expect(main.getByRole("button", { name: "직원", exact: true })).toHaveCount(0);
        await expect(main.getByRole("button", { name: "계정", exact: true })).toHaveCount(0);
      }
      await expect(main.getByRole("tablist")).toHaveCount(0);
      await expect(main.getByRole("toolbar")).toHaveCount(0);
      await expect(main.getByRole("textbox").or(main.getByRole("searchbox"))).toHaveCount(0);
      if ("record" in row) {
        // The page keeps one heading, but no longer the record's: its name and facts leave the page.
        await expect(main.getByRole("heading", { level: 1 })).toHaveCount(1);
        await expect(main.getByRole("heading", { level: 1 })).not.toHaveText(recordHead);
        await expect(main.getByText(facts)).toHaveCount(0);
        await expect(main.getByRole("link", { name: /읽기 유지 직원/ })).toHaveCount(0);
      } else await expect(head).toBeVisible();
      await expect(page.getByRole("navigation", { name: "주 메뉴" })).toBeVisible();
    } finally {
      release();
      await page.unrouteAll({ behavior: "wait" });
      await page.close();
    }
  });
});
