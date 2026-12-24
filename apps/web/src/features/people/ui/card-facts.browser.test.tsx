// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element, type Route } from "@playwright/test";
import { t } from "@console/i18n";
import { moveDetail } from "../../../../../../e2e/mock/lifecycle-sheets";
import { mockRoute } from "../../../../../../e2e/mock/route";
import { openCardHarness } from "./card-page.browser-harness";

let card: Awaited<ReturnType<typeof openCardHarness>>;
beforeAll(async () => {
  card = await openCardHarness("card-facts");
  await mockRoute(card.page, "get", "/api/v1/employees/{id}", { status: 200, json: moveDetail });
}, 120_000);
afterAll(() => card.close());

type FactsRead = "/personal-facts" | "/register-facts" | "/employment-facts";
/** The person's three facts reads, answered with one of them late. */
const lateFacts = (late: FactsRead, wait: number) => {
  const answer = (path: FactsRead, json: object) => [(url: URL) => url.pathname.endsWith(path), async (route: Route) => {
    if (path === late) await new Promise(done => setTimeout(done, wait));
    await route.fulfill({ json: { employee_id: moveDetail.employee.id, updated_at: "2026-01-01T00:00:00Z", ...json } });
  }] as const;
  return [
    answer("/personal-facts", { name_hanja: null, name_en: "Seoyeon Lee", nationality: "KR", personal_email: null, emergency_contacts: [], photo: null, group_service_start_date: null }),
    answer("/register-facts", { sex: "FEMALE", address: null, careers: [], exit_reason_code: null, exit_reason_label: null, register_note: null }),
    answer("/employment-facts", { birth_date: "1990-**-**", id_type: "RRN" }),
  ];
};

// The sections draw from the person's facts. Drawn before those reads answered, a field read "missing" (or "none")
// and the birth date then grew by its masked value and reveal button, pushing every row below it down under the reader.
test.each([
  { look: "baseline", late: "/employment-facts" },
  { look: "console", late: "/employment-facts" },
  { look: "console", late: "/register-facts" },
  { look: "console", late: "/personal-facts" },
] as const)("$look: the personal section draws once, in its final shape, when $late answers late", async ({ look, late }) => {
  const reads = lateFacts(late, 1000);
  for (const [url, handler] of reads) await card.page.route(url, handler);
  try {
    await card.page.goto(card.url(look));
    // The section's text and where the address row sits below its head: in the first frame that draws it, and once the birth date holds its value.
    const drawn = () => {
      const section = document.getElementById("s1");
      const row = document.getElementById("f-address");
      return section && row && { offset: row.getBoundingClientRect().top - section.getBoundingClientRect().top, text: section.textContent };
    };
    const first = await (await card.page.waitForFunction(drawn, undefined, { polling: "raf" })).jsonValue();
    await element(card.page.locator("#f-birth_date").getByRole("button", { name: t("empCard.reveal.open", { field: t("empCard.f.birth") }) })).toBeVisible();
    expect(first!.text).toContain(t("empCard.sex.FEMALE"));
    expect(first!.text).toContain("Seoyeon Lee");
    expect(await card.page.evaluate(drawn)).toEqual(first);
  } finally {
    for (const [url, handler] of reads) await card.page.unroute(url, handler);
  }
}, 90_000);

// A link to fix a field marks its row; the row is drawn only once the facts answer, and is marked then.
test.each(["baseline", "console"])("%s: a link to fix a field marks its row once the sections draw", async look => {
  const reads = lateFacts("/employment-facts", 500);
  for (const [url, handler] of reads) await card.page.route(url, handler);
  try {
    await card.page.goto(`${card.url(look)}&act=fix:address`);
    await element(card.page.locator("#f-address")).toHaveAttribute("data-edit", "");
  } finally {
    for (const [url, handler] of reads) await card.page.unroute(url, handler);
  }
}, 90_000);

// The sections wait for the person's facts. Asked for only once the record was drawn, they were a third wait after the
// person and the reader's grant, and the exit verb in the sections came seconds after the record on a slow server.
test.each(["baseline", "console"])("%s: the person's facts are asked for with the record's other reads, before it is drawn", async look => {
  const asked: string[] = [];
  const listen = (request: { url: () => string }) => void asked.push(new URL(request.url()).pathname);
  let release!: () => void;
  const held = new Promise<void>(done => { release = done; });
  const contracts = (url: URL) => url.pathname.endsWith("/contracts");
  const hold = async (route: Route) => { await held; await route.fallback(); };
  // The last test's page stops first, so none of its reads is counted here.
  await card.page.goto("about:blank");
  card.page.on("request", listen);
  await card.page.route(contracts, hold);
  try {
    await card.page.goto(card.url(look));
    await element.poll(() => asked.filter(path => /\/(personal-facts|register-facts|employment-facts)$/.test(path)).length).toBe(3);
    await element(card.page.getByRole("heading", { level: 1, name: moveDetail.employee.name })).toHaveCount(0);
  } finally {
    release();
    card.page.off("request", listen);
    await card.page.unroute(contracts, hold);
  }
}, 90_000);

// Read with the record, the facts are also waited for with it: the record is drawn once, its sections in place.
test.each(["baseline", "console"])("%s: the first frame that names the person draws the sections too", async look => {
  const reads = lateFacts("/personal-facts", 1000);
  for (const [url, handler] of reads) await card.page.route(url, handler);
  try {
    await card.page.goto(card.url(look));
    const named = await card.page.waitForFunction(name => [...document.querySelectorAll("h1")].some(h => h.textContent?.includes(name)) && { sections: !!document.getElementById("s1") }, moveDetail.employee.name, { polling: "raf" });
    expect(await named.jsonValue()).toEqual({ sections: true });
  } finally {
    for (const [url, handler] of reads) await card.page.unroute(url, handler);
  }
}, 90_000);
