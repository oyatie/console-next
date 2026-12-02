import { inlineUnitDetails } from "./structure-flows";
import { readdirSync, readFileSync } from "node:fs";
import { rawAnchors } from "./helpers/link-style";
import { expect, test, type Locator, type Page, type PlaywrightTestOptions } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { firstSignIn, go, kstDate, registerEmployee, stepUp, takeCode, vendorPage } from "./flows";
import { apiOf, bearerOf } from "./helpers/api";
import { openUnit } from "./helpers/structure";
import { moduleRecords } from "./perf/fixture";
import { staffedTenant } from "./setup-flows";

// Live test (owner, 2026-10-07): raw anchors rendered the browser's own link style, blue, purple once visited and
// underlined. app.css now styles every `a` (design-language §5.4). This walk visits every route of the app shell
// and fails on any anchor in the browser's default look: the UA link or visited colour, or an underline at rest
// drawn in the text's own colour (Classic's in-text link rests on the soft --primary-bd, never currentColor). Console
// underlines every link at rest in its own colour on purpose, so there only the colour and the axe rules apply.

const ROUTES = new URL("../apps/web/src/routes/", import.meta.url);
/** The paths a route file declares. A route that only redirects (`throw redirect(`, on its own line) is walked at its target. */
const pathsIn = (file: string) => readFileSync(new URL(file, ROUTES), "utf8").split("\n")
  .filter((l) => !l.includes("throw redirect("))
  .flatMap((l) => [...l.matchAll(/path: "(\/[^"]*)"/g)].map((m) => m[1]!));
/** Every path the router declares, read from its source so a new screen is walked without editing this list. */
// One whose screen renders a <Navigate> is walked too and checked where it lands.
const declared = readdirSync(ROUTES).filter((f) => f.endsWith(".ts")).flatMap(pathsIn);
// Not shell screens: the sign-in pages are walked signed out below, the vendor console with the vendor, the
// passkey enrolment only exists mid sign-in, and the gallery is dev-only (visual.spec.ts audits it).
// A 발령 공고 exists only after a bulk batch; people-actions/notice.spec walks the notice page itself. An issued
// 증명서 exists only after issuance (its register opens rows, not links); certificates.spec walks and audits it.
// The record-routes journey creates the approval, privacy request and payroll run and audits their links.
const ELSEWHERE = new Set(["/account/privacy/intake/$id", "/approvals/$approvalId", "/payroll/runs/$id", "/login", "/setup-passkey", "/platform", "/_gallery", "/people/notices/$noticeId", "/people/certificates/$certificateId"]);
// The optional modules' routes are served only to an enrolled tenant. The second walk below covers them on a tenant
// that has them, with the policy draft the module fixture writes and a lifecycle, which only a governed hold starts;
// the first walk covers the rest.
const SEEDED = new Set([...["consulting.ts", "equipment.ts", "evaluation.ts", "notices.ts", "work-orders.ts"].flatMap(pathsIn), "/access/policies/$draftId", "/audit/lifecycles/$objectType/$objectId"]);
const statics = new Set(declared.filter((p) => !p.includes("$")));
/** A dynamic route's matcher: any value for its params, but never a static path (/people/new is not /people/$id). */
const pattern = (p: string) => {
  const re = new RegExp(`^${p.replace(/\$[A-Za-z]+/g, "[^/]+")}$`);
  return { test: (path: string) => re.test(path) && !statics.has(path) };
};
type Seed = PlaywrightTestOptions["storageState"];

/**
 * In-app navigation to `path`, then waits for its screen: a fresh h1 (the last screen's stays while a lazy chunk loads;
 * a screen without an h1 of its own, such as the bulk move, moves on after 5 s) and a settled page.
 */
async function walkTo(page: Page, path: string) {
  await page.locator("h1").evaluateAll((hs) => hs.forEach((h) => h.setAttribute("data-walked", "")));
  await go(page, path, true);
  await expect(page.locator("h1:not([data-walked])").first()).toBeVisible({ timeout: 5_000 }).catch(() => {});
  await settled(page);
}

/**
 * Two reads of the page 250 ms apart agree and nothing is busy, so links drawn from its reads are on it. Busy is read
 * as the router's readiness reads it: a failed read keeps its room with a hidden, inert loading shape, which tells
 * no one anything.
 */
async function settled(page: Page) {
  let last = "";
  await expect
    .poll(async () => {
      const now = await page.locator("body").innerHTML();
      const busy = await page.evaluate(() => [...document.querySelectorAll('[aria-busy="true"]')].some((el) => !el.closest('[hidden],[inert],[aria-hidden="true"]')));
      const same = now === last && !busy;
      last = now;
      return same;
    }, { intervals: [250] })
    .toBe(true);
}

/**
 * Walks `start` as `page`'s account and checks each screen's anchors into `found`. Each route still `open` is reached
 * through the first link on a walked screen that matches it, and leaves `open` once walked.
 */
async function walk(page: Page, start: string[], open: Map<string, ReturnType<typeof pattern>>, found: string[], storageState: Seed) {
  const queue = [...start];
  const walked = new Set<string>();
  while (queue.length) {
    const path = queue.shift()!;
    if (walked.has(path)) continue;
    walked.add(path);
    for (const [p, re] of open) if (re.test(path)) open.delete(p);
    await walkTo(page, path);
    found.push(...(await rawAnchors(page, path, storageState)));
    const hrefs = await page.locator("a[href^='/']").evaluateAll((as) => as.map((a) => new URL((a as HTMLAnchorElement).href).pathname));
    for (const [p, re] of open) {
      const hit = hrefs.find((h) => re.test(h));
      if (!hit || queue.includes(hit)) continue;
      queue.push(hit);
      open.delete(p);
    }
  }
}

const dynamics = (paths: Iterable<string>) => new Map([...paths].filter((p) => p.includes("$")).map((p) => [p, pattern(p)]));

test("no anchor on any route renders the browser's default link style", { tag: ["@smoke", "@regression"] }, async ({ browser, storageState }) => {
  test.setTimeout(900_000);
  const found: string[] = [];

  const out = await (await browser.newContext()).newPage();
  await out.goto("/login");
  await expect(out.locator("h1").first()).toBeVisible();
  found.push(...(await rawAnchors(out, "/login", storageState)));

  const vendor = await vendorPage(browser);
  await go(vendor, "/platform");
  await settled(vendor);
  found.push(...(await rawAnchors(vendor, "/platform", storageState)));

  const { admin } = await staffedTenant(browser, "links", "링크상사");
  const registration = admin.waitForRequest((r) => r.method() === "POST" && /\/api\/v1\/employees$/.test(r.url()));
  await registerEmployee(admin, { name: "한링크", number: "LK-0001", position: "사원" });
  const requestKey = (await registration).headers()["idempotency-key"]!;
  const person = new URL(admin.url()).pathname;
  // An exit case, so /people/exits/$id and the person page's exit block have their links.
  await admin.getByRole("button", { name: "퇴직 보고" }).click();
  const sheet = admin.getByRole("dialog");
  await sheet.getByRole("textbox", { name: /^마지막 근무일/ }).fill(kstDate(7));
  await sheet.getByLabel("퇴직 경위").fill("이직");
  await sheet.getByRole("button", { name: "퇴직 보고 1명 적용" }).click();
  await expect(sheet).toBeHidden();
  await expect(admin.getByRole("region", { name: "퇴직", exact: true })).toContainText("보고됨");
  // An org change (its record is /org/changes/$id) and a role (the roles list links /access/roles/$roleId).
  // The company structure chart (cs-chart) replaced the org tree's rows: the unit's box opens its panel.
  const hq = await openUnit(admin, "본사");
  await hq.getByRole("button", { name: "부서 추가" }).click();
  await hq.getByRole("textbox", { name: /^본사 아래 새 부서 이름/ }).fill("총무부");
  await inlineUnitDetails(admin, hq);
  await hq.getByRole("button", { name: "부서 추가", exact: true }).click();
  // The user stays on the chart; the receipt links the change's record (org-19).
  await admin.getByRole("status").getByRole("link", { name: /^OC-\d{4}-\d{4} 기록 보기$/ }).click();
  await expect(admin).toHaveURL(/\/org\/changes\/[0-9a-f-]+/);
  const change = new URL(admin.url()).pathname;
  await go(admin, "/access/roles/new");
  await admin.getByRole("textbox", { name: /^역할 이름/ }).fill("링크 조회");
  await admin.getByRole("checkbox", { name: "인사기본 조회" }).click();
  await admin.getByRole("button", { name: "역할 추가" }).click();
  await expect(admin).toHaveURL(/\/access\/roles$/);

  // Outcome lookup is a form, so walk its dynamic route through that entry as well as record links.
  await go(admin, "/requests");
  await admin.getByRole("textbox", { name: "요청 번호 또는 요청 키" }).fill(requestKey);
  await admin.getByRole("button", { name: "결과 확인" }).click();
  await expect(admin).toHaveURL(/\/requests\/[0-9a-f-]+$/);
  const outcome = new URL(admin.url()).pathname;

  // Static routes first; each dynamic route is reached through the first link on a walked screen that matches it.
  const shell = declared.filter((p) => !ELSEWHERE.has(p) && !SEEDED.has(p));
  const open = dynamics(shell);
  await walk(admin, [...shell.filter((p) => statics.has(p)), person, change, outcome], open, found, storageState);
  expect([...open.keys()], "routes no walked screen linked to").toEqual([]);
  expect(found, found.join("\n")).toEqual([]);
});

test("no anchor on an optional module's route or an API-made record renders the browser's default link style", { tag: ["@smoke", "@regression"] }, async ({ browser, storageState }) => {
  test.setTimeout(600_000);
  const found: string[] = [];
  const { admin } = await staffedTenant(browser, "module-links", "모듈링크상사");
  await registerEmployee(admin, { name: "한모듈", number: "LM-0001", position: "사원" });
  const person = new URL(admin.url()).pathname;
  // The person's own account: the evaluation below names it subject and reviewer, so its tasks link the review.
  await admin.getByRole("button", { name: "계정 초대", exact: true }).click();
  await stepUp(admin.getByRole("dialog", { name: "계정 초대" }), "패스키로 확인하고 계정 초대", admin.getByLabel("일회용 코드"));
  const reviewer = await firstSignIn(browser, await takeCode(admin));

  // The route-load fixture enrolls the optional modules as the release operator does, writes a policy draft and one
  // record per module through the API, and invites the granted colleague who holds consulting and rental cases,
  // which the operations account does not.
  // shortcut: these records come from the API, not their create screens; each module's own journey would prove those.
  await loadCatalog("ko");
  const api = apiOf(admin, bearerOf(admin));
  const colleague = await moduleRecords(admin, {}, person.split("/").at(-1)!, reviewer);
  // No screen starts a lifecycle: its first governed hold registers one, and the audit entry of that hold links it.
  const held = await api(`/lifecycles/document/${crypto.randomUUID()}/hold`, "POST", { legalHold: true }, { "Idempotency-Key": crypto.randomUUID() });
  expect(held.status(), await held.text()).toBe(200);

  /**
   * A record its list links only once a control is pressed (a row opens its pane, a tab its rows): the anchors drawn
   * then are checked, and the record's link followed. A page already on `where` stays, with what its caller narrowed.
   */
  const through = async (page: Page, where: string, press: Locator, link: string) => {
    if (new URL(page.url()).pathname !== where) await go(page, where);
    await press.click();
    await settled(page);
    found.push(...(await rawAnchors(page, `${where} (opened)`, storageState)));
    const record = page.getByRole("link", { name: link, exact: true });
    await expect(record, `${where}: the opened view links its record`).toBeVisible();
    await record.click();
    await page.waitForURL((url) => url.pathname !== where);
    return new URL(page.url()).pathname;
  };
  const asset = await through(admin, "/equipment", admin.getByRole("row", { name: /CFO25-0001/ }), t("equipment.openAsset"));
  const cycle = await through(admin, "/evaluation", admin.getByRole("row", { name: /Synthetic review/ }), t("evaluation.details"));
  const draft = await through(admin, "/access/policies", admin.getByRole("button", { name: t("accessPolicies.tab.drafts"), exact: true }), t("accessPolicies.openDraft"));
  // The audit log opens its newest entry; the target filter finds the hold's.
  const hold = admin.getByRole("row").filter({ hasText: "object_lifecycle · document:" }).first();
  await go(admin, "/audit");
  await admin.getByRole("textbox", { name: t("audit.log.filter.targetType") }).fill("object_lifecycle");
  await admin.getByRole("button", { name: t("audit.log.filter.apply") }).click();
  await expect(hold).toBeVisible();
  const lifecycle = await through(admin, "/audit", hold, t("audit.lifecycle.open"));
  const engagement = await through(colleague, "/consulting", colleague.getByRole("row", { name: /Synthetic engagement/ }), t("consulting.detail"));
  const rental = await through(colleague, "/equipment-3r/rental-cases", colleague.getByRole("row", { name: /Synthetic rental customer/ }), t("equipment.openRental"));

  const open = dynamics(SEEDED);
  const modules = [...SEEDED].filter((p) => statics.has(p));
  // The module screens are walked by both accounts, as each is served different ones; the reviewer's own tasks
  // link the review.
  await walk(admin, [...modules, asset, cycle, draft, lifecycle], open, found, storageState);
  await walk(colleague, [...modules, engagement, rental], open, found, storageState);
  await walk(reviewer, ["/me/evaluations"], open, found, storageState);
  expect([...open.keys()], "routes no walked screen linked to").toEqual([]);
  expect(found, found.join("\n")).toEqual([]);
});
