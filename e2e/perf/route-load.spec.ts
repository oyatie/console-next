// SPDX-License-Identifier: LicenseRef-Proprietary
import { execFileSync } from "node:child_process";
import { mkdir, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import path from "node:path";
import { expect, type BrowserContext } from "@playwright/test";
import { vendorPage } from "../flows";
import { routeList } from "../helpers/route-list";
import { test } from "./transport";
import { budget } from "./budget";
import { buildTenant, colleagueRoutes, reviewerRoutes } from "./fixture";
import { assertBudget, measure, observePaint, reportActivity, summarize, type Sample } from "./measurement";

test("native collector rejects a held read; unsupported LCP stays unknown", { tag: "@perf" }, async ({ page }) => {
  await page.addInitScript(observePaint);
  const origin = "http://measurement.invalid";
  await page.route(`${origin}/people`, route => route.fulfill({ contentType: "text/html", body: `<!doctype html><html><body>
    <small>Loading</small><script>
      history.replaceState({__TSR_key:'sample'}, '');
      fetch('/api/v1/employees').then(r => r.json()).then(() => {
        document.body.innerHTML = '<main><p style="font-size:40px">${"가상 직원 명부 ".repeat(100)}</p></main><span hidden data-route-ready="/people" data-route-key="sample"></span>';
      });
    </script></body></html>` }));
  await page.route(`${origin}/api/v1/employees`, async route => {
    await new Promise(resolve => setTimeout(resolve, budget.ms + 500));
    await route.fulfill({ json: { items: [] } });
  });
  const sample = await measure(page, `${origin}/people`);
  expect(sample.errors).toEqual([]);
  expect(sample.requests).toEqual({ "GET /api/v1/employees": 1 });
  const supported = await page.evaluate(() => PerformanceObserver.supportedEntryTypes.includes("largest-contentful-paint"));
  if (supported) expect(sample.lcp_ms).toBeGreaterThan(budget.ms);
  else expect(sample.lcp_ms).toBeNull();
  expect(() => assertBudget(summarize("/people", "cold", Array.from({ length: budget.samples }, () => sample)))).toThrow();
});

test("request collector names only overlapping identical reads", { tag: "@perf" }, async ({ page }) => {
  await page.addInitScript(observePaint);
  const origin = "http://requests.invalid";
  await page.route(`${origin}/measure`, route => route.fulfill({ contentType: "text/html", body: `<!doctype html><main>측정</main>
    <span hidden data-route-ready="" data-route-key="sample"></span><script>
      history.replaceState({__TSR_key:'sample'}, '');
      Promise.all([
        fetch('/api/v1/employees/1?view=card'), fetch('/api/v1/employees/1?view=card'), fetch('/api/v1/employees/2?view=card'),
        fetch('/api/v1/users/me'), fetch('/api/v1/users/me', {headers:{'x-last-interaction':'intentional'}})
      ]).then(() => fetch('/api/v1/employees/1?view=card')).then(() => document.querySelector('[data-route-ready]').dataset.routeReady='/measure');
    </script>` }));
  await page.route(`${origin}/api/**`, async route => {
    await new Promise(resolve => setTimeout(resolve, 50));
    await route.fulfill({ json: {} });
  });
  const sample = await measure(page, `${origin}/measure`);
  expect(sample.requests).toMatchObject({
    "GET /api/v1/employees/1?view=card": 3,
    "GET /api/v1/employees/2?view=card": 1,
    "GET /api/v1/users/me": 2,
  });
  expect((sample as Sample & { repeated_requests?: string[] }).repeated_requests).toEqual(["GET /api/v1/employees/1?view=card"]);
  expect(summarize("/measure", "warm", [sample]).n_plus_one).toEqual(["GET /api/v1/employees/1?view=card"]);
  // A record page that never reads its record (a refusal, another screen) did not measure the record.
  const id = "01a22be6-973c-7725-8f37-32cc28c93e4b";
  for (const reads of [`/api/v1/records/${id}`, "/api/v1/me/tasks"]) {
    await page.route(`${origin}/records/${id}`, route => route.fulfill({ contentType: "text/html", body: `<!doctype html><main>Record</main>
      <span hidden data-route-ready="" data-route-key="sample"></span><script>
        history.replaceState({__TSR_key:'sample'}, '');
        fetch('${reads}').then(() => document.querySelector('[data-route-ready]').dataset.routeReady='/records/${id}');
      </script>` }));
    expect((await measure(page, `${origin}/records/${id}`)).errors).toEqual(reads.includes(id) ? [] : [`no read of record ${id}`]);
    await page.unroute(`${origin}/records/${id}`);
  }
});

test("a previous document's event stream is outside the next load", { tag: "@perf" }, async ({ page }) => {
  let activityStatus = 503;
  const server = createServer((request, response) => {
    if (request.url === "/api/v1/users/me") { response.writeHead(activityStatus).end(); return; }
    if (request.url === "/api/v1/events") {
      response.writeHead(200, { "content-type": "text/event-stream" });
      response.write("data: ready\n\n");
      return;
    }
    if (request.url === "/api/v1/employees") { response.writeHead(503).end(); return; }
    if (request.url === "/access") { response.writeHead(302, { location: "/access/roles" }).end(); return; }
    if (request.url === "/people/requests") { response.writeHead(302, { location: "/requests" }).end(); return; }
    if (request.url === "/wrong") { response.writeHead(302, { location: "/next" }).end(); return; }
    if (!["/old", "/next", "/bad", "/access/roles", "/requests"].includes(request.url ?? "")) { response.writeHead(404).end(); return; }
    response.setHeader("content-type", "text/html");
    response.end(`<!doctype html><main><h1>가상 직원 명부</h1></main><span hidden data-route-ready="${request.url === "/bad" ? "" : request.url}" data-route-key="sample"></span><script>history.replaceState({__TSR_key:'sample'},'');onkeydown=()=>fetch('/api/v1/users/me',{headers:{'x-last-interaction':String(Date.now())}});${request.url === "/old" ? "new EventSource('/api/v1/events');" : request.url === "/bad" ? "fetch('/api/v1/employees').then(() => document.querySelector('[data-route-ready]').dataset.routeReady='/bad');" : ""}</script>`);
  });
  await new Promise<void>(resolve => server.listen(0, "127.0.0.1", resolve));
  try {
    const origin = `http://127.0.0.1:${(server.address() as import("node:net").AddressInfo).port}`;
    await page.addInitScript(observePaint);
    const stream = page.waitForResponse(r => new URL(r.url()).pathname === "/api/v1/events");
    await page.goto(`${origin}/old`);
    await stream;
    const sample = await measure(page, `${origin}/next`);
    expect(sample.errors).toEqual([]);
    expect(sample.requests).toEqual({});
    const activityErrors = await reportActivity(page);
    expect(activityErrors).toEqual(["activity GET /api/v1/users/me 503"]);
    const row = summarize("/next", "warm", Array.from({ length: budget.samples }, () => ({ ...sample, errors: activityErrors })));
    expect(row.status).toBe("unknown");
    expect(() => assertBudget(row)).toThrow();
    activityStatus = 200;
    expect(await reportActivity(page)).toEqual([]);
    await page.evaluate(() => { window.onkeydown = null; });
    page.setDefaultTimeout(250);
    expect(await reportActivity(page)).not.toEqual([]);
    page.setDefaultTimeout(30_000);
    const refused = await measure(page, `${origin}/bad`);
    expect(refused.errors).toContain("GET /api/v1/employees 503");
    expect(await reportActivity(page)).toEqual([]);
    const redirected = await measure(page, `${origin}/access`);
    expect(redirected.errors).toEqual([]);
    expect(redirected.final_path).toBe("/access/roles");
    page.setDefaultTimeout(1000);
    const appForward = await measure(page, `${origin}/people/requests`);
    expect(appForward.errors).toEqual([]);
    expect(appForward.final_path).toBe("/requests");
    const wrong = await measure(page, `${origin}/wrong`);
    expect(wrong.lcp_ms).toBeNull();
    expect(wrong.errors).not.toEqual([]);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
  }
});

test("a read the previous document starts during the next navigation is outside that load", { tag: "@perf" }, async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "This engine starts no read from the previous page while the next document is pending");
  let signal: import("node:http").ServerResponse | undefined;
  let reads = 0;
  let lateRead = () => {};
  const late = new Promise<void>(resolve => { lateRead = resolve; });
  const server = createServer((request, response) => {
    // Complete a failed read on the old page before allowing the new document to commit.
    // Two overlapping old reads then stay pending across the commit, even if the browser aborts them early.
    if (request.url === "/api/v1/outgoing") { response.writeHead(503).end(); return; }
    if (request.url === "/api/v1/signal") { signal = response; return; }
    if (request.url === "/api/v1/item" && ++reads <= 2) { if (reads === 2) lateRead(); return; }
    if (request.url === "/api/v1/item" || request.url === "/api/v1/pair") { setTimeout(() => response.end("{}"), 50); return; }
    const ready = `<main><h1>Directory</h1></main><span hidden data-route-ready="" data-route-key="sample"></span>`;
    response.setHeader("content-type", "text/html");
    if (request.url === "/old") {
      response.end(`<!doctype html>${ready}<script>
        history.replaceState({__TSR_key:'sample'},'');
        fetch('/api/v1/signal').then(() => fetch('/api/v1/outgoing')).then(() => {
          fetch('/api/v1/item',{cache:'no-store'});
          fetch('/api/v1/item',{cache:'no-store'});
        });
      </script>`);
      return;
    }
    if (request.url !== "/next") { response.writeHead(404).end(); return; }
    signal?.end("{}");
    // The page's own forward (a same-document navigation) falls between two overlapping reads, which still count.
    void late.then(() => response.end(`<!doctype html>${ready}<script>history.replaceState({__TSR_key:'sample'},'');const first=fetch('/api/v1/pair');
      history.replaceState({__TSR_key:'sample'},'','/next?forwarded');
      Promise.all([fetch('/api/v1/item'),first,fetch('/api/v1/pair')]).then(() => document.querySelector('[data-route-ready]').dataset.routeReady='/next?forwarded');</script>`));
  });
  await new Promise<void>(resolve => server.listen(0, "127.0.0.1", resolve));
  try {
    const origin = `http://127.0.0.1:${(server.address() as import("node:net").AddressInfo).port}`;
    await page.addInitScript(observePaint);
    await page.goto(`${origin}/old`);
    await expect.poll(() => signal).toBeDefined();
    const sample = await measure(page, `${origin}/next`);
    expect(reads).toBe(3);
    expect(sample.errors).toEqual([]);
    expect(sample.final_path).toBe("/next");
    expect(sample.requests).toEqual({ "GET /api/v1/pair": 2, "GET /api/v1/item": 1 });
    expect(sample.repeated_requests).toEqual(["GET /api/v1/pair"]);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
  }
});

test("cold and warm route LCP at the synthetic tenant size, with a held-read control", { tag: "@perf" }, async ({ browser, baseURL, storageState, transports }, info) => {
  test.setTimeout(1_200_000);
  expect(process.env.E2E_SERVED, "lab evidence requires the built application").toBe("1");
  const dir = path.resolve(process.env.PERF_EVIDENCE_DIR ?? "");
  expect(process.env.PERF_EVIDENCE_DIR && path.relative(process.cwd(), dir).startsWith(`..${path.sep}`), "PERF_EVIDENCE_DIR must be outside the repository").toBeTruthy();
  expect(new URL(baseURL!).protocol, "use the paired perf profile").toBe("https:");
  const probe = await browser.newPage();
  const supported = await probe.evaluate(() => PerformanceObserver.supportedEntryTypes.includes("largest-contentful-paint"));
  await probe.close();
  test.skip(!supported, "This engine does not expose native LCP; no load evidence can be claimed");
  const rows: (ReturnType<typeof summarize> & { protocol: string })[] = [];
  const comparison: typeof rows = [];
  const report = {
    commit: execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim(), run_at: new Date().toISOString(),
    transports: transports.map(({ protocol }) => protocol),
    source_command: `E2E_SERVED=1 E2E_PERF=1 E2E_PERF_TRANSPORTS=${process.env.E2E_PERF_TRANSPORTS ?? "h2"} E2E_BROWSER=${browser.browserType().name()} npx playwright test --config=playwright.perf.config.ts --project=${info.project.name}`,
    browser: browser.browserType().name(), build: "served", budget, negative_control: {} as object, failure: null as string | null, rows, comparison,
  };
  await mkdir(dir, { recursive: true });
  const save = () => writeFile(path.join(dir, "route-load.json"), JSON.stringify(report, null, 2) + "\n");
  let context: BrowserContext | undefined;
  try {
    const { admin, urls, colleague, reviewer } = await test.step("Build the synthetic tenant through product controls", () => buildTenant(browser, storageState), { timeout: 1_200_000 });
    test.setTimeout(budget.run_ms);
    const vendor = await vendorPage(browser);
    const states = { tenant: await admin.context().storageState(), vendor: await vendor.context().storageState(), colleague: await colleague.context().storageState(), reviewer: await reviewer.context().storageState() };
    const origin = new URL(admin.url()).origin;
    // A setup tab must not later rotate the cookie copied into the measured context.
    await admin.context().close();
    await vendor.context().close();
    await colleague.context().close();
    await reviewer.context().close();
    const fresh = async (realm: keyof typeof states, engine = browser, width = 1440) => {
      context = await engine.newContext({ storageState: states[realm], baseURL: origin, ignoreHTTPSErrors: true, locale: "ko-KR", timezoneId: "Asia/Seoul", viewport: { width, height: 900 }, serviceWorkers: "block" });
      context.setDefaultTimeout(30_000);
      await context.addInitScript(observePaint);
      return context.newPage();
    };
    // Hold the document GET so an early shell candidate cannot hide the delayed read from native LCP.
    const control = await fresh("tenant");
    let holds = 0;
    await control.route(`${origin}/`, async route => {
      holds++;
      await new Promise(resolve => setTimeout(resolve, budget.ms + 500));
      await route.continue();
    });
    const held = await measure(control, "/");
    const heldRow = summarize("/", "cold", Array.from({ length: budget.samples }, () => held));
    report.negative_control = { held_ms: budget.ms + 500, holds, sample: held, rejected: false };
    expect(holds).toBeGreaterThan(0);
    expect(held.lcp_ms).toBeGreaterThan(budget.ms);
    expect(() => assertBudget(heldRow)).toThrow();
    report.negative_control = { held_ms: budget.ms + 500, holds, sample: held, rejected: true };
    states.tenant = await context!.storageState();
    await context!.close();
    context = undefined;
    const failures: string[] = [];
    let lastNavigation = 0;
    const realmOf = (route: string) => route === "/platform" ? "vendor" : colleagueRoutes.includes(route) ? "colleague" : reviewerRoutes.includes(route) ? "reviewer" : "tenant";
    // Visit the sessions the tenant routes leave unused before their idle cutoff.
    const desk = [...routeList].sort((a, b) => Number(realmOf(b.path) !== "tenant") - Number(realmOf(a.path) !== "tenant")).map(({ path }) => ({ path, width: 1440 }));
    // The two lists people open most on a phone, at its width: rows of their own beside the desk's.
    for (const { path: route, width } of [...desk, ...["/people", "/inbox"].map(path => ({ path, width: 390 }))]) {
      const name = width === 1440 ? route : `${route} at ${width} px`;
      const realm = realmOf(route);
      const url = urls[route] ?? route;
      for (const transport of transports) {
        const samples = { cold: [] as Awaited<ReturnType<typeof measure>>[], warm: [] as Awaited<ReturnType<typeof measure>>[] };
        if (!url.includes("$")) {
          for (let n = 0; n < budget.samples; n++) {
            const page = await fresh(realm, transport.browser, width);
            for (const cache of ["cold", "warm"] as const) {
              // Full navigations refresh the same session (60/min); pacing is outside the measured navigation.
              await new Promise(resolve => setTimeout(resolve, Math.max(0, 1050 - (Date.now() - lastNavigation))));
              lastNavigation = Date.now();
              samples[cache].push(await measure(page, url, cache === "cold" ? transport.protocol : undefined));
            }
            if (realm !== "vendor") {
              // Input ends native LCP observation: report real activity only after both samples are captured.
              samples.warm.at(-1)!.errors.push(...await reportActivity(page));
            }
            states[realm] = await context!.storageState();
            await context!.close();
            context = undefined;
            if (samples.cold.at(-1)?.errors.length || samples.warm.at(-1)?.errors.length) break;
          }
        }
        for (const cache of ["cold", "warm"] as const) {
          const row = { ...summarize(name, cache, samples[cache]), protocol: transport.protocol };
          (transport.protocol === "h2" ? rows : comparison).push(row);
          console.log(`${transport.protocol} ${name} ${cache} p95=${row.lcp_p95_ms ?? "unknown"}ms (${row.sample_count} samples)`);
          try { assertBudget(row); } catch (error) { failures.push((error as Error).message); }
        }
        await save();
      }
    }
    expect(failures, "route-load.json retains every measured route, including reds and unknowns").toEqual([]);
  } catch (error) {
    report.failure = (error as Error).message;
    throw error;
  } finally {
    await context?.close();
    await save();
  }
});
