// SPDX-License-Identifier: LicenseRef-Proprietary
import { existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { expect, type Browser, type Page } from "@playwright/test";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { firstSignIn, go, kstDate, unique } from "../flows";
import { apiOf, bearerOf, stepUpAssertion } from "../helpers/api";
import { firstWorkplace } from "../helpers/entity";
import { openTenant } from "../helpers/tenant";
import { registration } from "../perf/fixture";
import { activatePendingGrants } from "../second-person-fixture";
import { registerEntity, setupCompany, startOperations } from "../setup-flows";
import { CACHE_DIR } from "../slot";
import { rosterXlsx } from "../workbook";
import { authenticatorOf } from "../auth";
import { retried, seedOperations, sheddingRetries } from "./world-operations";
import { specialists, type Person, type Who, type World } from "./world-types";

// The persona world: one synthetic group of 1,000 people in three legal entities and eight workplaces, two
// departments each, built once per database through the product (the setup screens for what only they offer, the
// API under the operator's own session for the rest) and kept in the slot's cache. Every name is Latin and made up.

const WORLD = `${CACHE_DIR}/persona-world-v3.json`;
/** Where a persona's passkey is kept between tests: the server refuses a signature counter that does not move on. */
export const passkeyFile = (who: Who) => `${CACHE_DIR}/persona-${who}-passkey.json`;
/** Saves the page's passkey (with its advanced counter) for the next sign-in as `who`. */
export async function keepPasskey(who: Who, page: Page) {
  writeFileSync(passkeyFile(who), JSON.stringify(await authenticatorOf(page).export()));
}
const LOCK = `${CACHE_DIR}/persona-world.lock`;
const VENDOR = `${CACHE_DIR}/vendor-passkey.json`;

/** Three legal entities and their workplaces; the second workplace of the first entity is persona B's. */
const GROUP = [
  { entity: "Persona Alpha", workplaces: ["Alpha Seoul", "Alpha Busan", "Alpha Incheon"] },
  { entity: "Persona Beta", workplaces: ["Beta Daejeon", "Beta Gwangju", "Beta Ulsan"] },
  { entity: "Persona Gamma", workplaces: ["Gamma Suwon", "Gamma Jeju"] },
] as const;
const B_WORKPLACE = "Alpha Busan";
const UNITS = ["Operations", "Support"] as const;
/** People per department: persona B's workplace is small (the local admin's 20), the rest share the remainder. */
const IN_SCOPE_PER_UNIT = 10;
const TOTAL = 1000;

// Made-up given and family names: no family name begins another, so a whole-word scan never confuses two people.
const GIVEN = ["Ari", "Bora", "Chan", "Dana", "Eun", "Gyu", "Hana", "Ino", "Jae", "Kyo", "Lia", "Min", "Nari", "Ona", "Pyo", "Rin", "Sol", "Tae", "Ume", "Vin", "Woo", "Yul", "Zia", "Ahn", "Bae", "Cho", "Dae", "Eli", "Fay", "Gil", "Hye", "Ija", "Jin", "Koa", "Lyn", "Moa", "Nuo", "Ori", "Pia", "Quin"];
const FAMILY = ["Kang", "Moon", "Seo", "Yoon", "Baek", "Jeon", "Ryu", "Shin", "Hwang", "Oh", "Noh", "Ha", "Kwak", "Song", "Yang", "Bang", "Do", "Gong", "Heo", "Ju", "Lim", "Min", "Nam", "Pyeon", "Sim", "Tak", "Uhm", "Woo", "Yeo", "Ji"];

/** The world for this database: read from the cache when it was built on it, else built (one builder at a time). */
export async function personaWorld(browser: Browser): Promise<World> {
  mkdirSync(CACHE_DIR, { recursive: true });
  for (;;) {
    try {
      mkdirSync(LOCK);
      break;
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
      // A builder killed mid-way leaves its lock: taken over after an hour, longer than any build.
      if (Date.now() - (statSync(LOCK, { throwIfNoEntry: false })?.mtimeMs ?? Date.now()) > 3_600_000) rmSync(LOCK, { recursive: true, force: true });
      await new Promise((r) => setTimeout(r, 1000));
    }
  }
  try {
    const kept = existsSync(WORLD) ? (JSON.parse(readFileSync(WORLD, "utf8")) as World) : null;
    if (kept?.vendor && kept.vendor === vendorCredential() && specialists.every(who => kept.accounts[who] && existsSync(passkeyFile(who)))) return kept;
    const world = await buildWorld(browser);
    writeFileSync(WORLD, JSON.stringify(world, null, 2));
    return world;
  } finally {
    rmSync(LOCK, { recursive: true, force: true });
  }
}

/** The vendor passkey's id: a reset database enrols a new one, so a world kept under another belongs to a dropped database. */
const vendorCredential = () => (existsSync(VENDOR) ? (JSON.parse(readFileSync(VENDOR, "utf8")) as { credentialId: string }[])[0]?.credentialId ?? "" : "");

/** The roster: unique Latin names, fixed-width numbers, and dates well before the audited month. */
function roster(units: { name: string; workplace: string }[], inScope: string) {
  const rows: { number: string; name: string; unit: string; workplace: string; hired: string }[] = [];
  const outside = units.filter((u) => u.workplace !== inScope);
  const perOutside = Math.floor((TOTAL - IN_SCOPE_PER_UNIT * UNITS.length) / outside.length);
  for (const unit of units) {
    const n = unit.workplace === inScope ? IN_SCOPE_PER_UNIT : perOutside + (unit === outside.at(-1) ? TOTAL - IN_SCOPE_PER_UNIT * UNITS.length - perOutside * outside.length : 0);
    for (let k = 0; k < n; k++) {
      const i = rows.length;
      rows.push({
        number: `PA${String(i + 1).padStart(4, "0")}`, name: `${GIVEN[i % GIVEN.length]} ${FAMILY[Math.floor(i / GIVEN.length) % FAMILY.length]}`,
        unit: unit.name, workplace: unit.workplace, hired: `${2012 + (i % 13)}-${String((i % 12) + 1).padStart(2, "0")}-${String((i % 27) + 1).padStart(2, "0")}`,
      });
    }
  }
  return rows;
}

async function buildWorld(browser: Browser): Promise<World> {
  const [first, ...rest] = GROUP;
  // A suffix per attempt: an attempt that died half-way leaves its tenant behind, and the next must not collide with it.
  const slug = `persona-${Date.now().toString(36)}`;
  const owner = await openTenant(browser, slug, "Persona Group");
  // Read after the tenant is opened: opening it enrolled the vendor on a fresh database.
  const vendor = vendorCredential();
  expect(vendor, "the vendor passkey this world is built under").not.toBe("");
  owner.setDefaultTimeout(120_000);
  const token = bearerOf(owner), api = apiOf(owner, token);
  const json = async <T>(path: string, method = "GET", body?: object, status = method === "GET" ? 200 : undefined, headers?: Record<string, string>) => {
    const response = await retried(() => api(path, method, body, headers));
    const text = await response.text();
    if (status) expect(response.status(), `${method} ${path}: ${text}`).toBe(status);
    else expect(response.ok(), `${method} ${path}: ${text}`).toBe(true);
    return (text ? JSON.parse(text) : null) as T;
  };

  // 1. Entities and their first workplaces through the setup screens (certificates, addresses); the rest by API.
  await setupCompany(owner, first.entity, first.workplaces[0]);
  for (const [i, group] of rest.entries()) {
    await go(owner, "/org/entities/new");
    await registerEntity(owner, group.entity, false, undefined, registration(i + 1));
    await firstWorkplace(owner, group.entity, group.workplaces[0]);
  }
  const entities = (await json<components["schemas"]["LegalEntityList"]>("/legal-entities")).items;
  const entityOf = (name: string) => entities.find((e) => JSON.stringify(e).includes(name))!;
  for (const group of GROUP) {
    const entity = entityOf(group.entity);
    // The address the screens recorded for this entity, reused for its further workplaces (no certificate yet).
    const address = findAddress(await json(`/legal-entities/${entity.id}`));
    expect(address, `${group.entity}: an address to reuse`).toBeTruthy();
    for (const name of group.workplaces.slice(1)) {
      await json(`/legal-entities/${entity.id}/workplaces`, "POST", {
        name, reg_mode: "LATER", registration_id: null, same_address_as_registration: false, address, opened_on: "2020-03-02",
        is_head_office: false, insurance: { shortcut: "ALL_ESTABLISHED_NUMBERS_LATER", insurers: [] },
      }, 201, { "Idempotency-Key": crypto.randomUUID() });
    }
  }
  const placed = (await json<components["schemas"]["LegalEntityList"]>("/legal-entities")).items.flatMap((e) =>
    e.workplaces.map((w) => ({ id: w.id, name: nameOf(w), entity: e.id, branch: w.default_branch_id ?? "" })));
  const places = placed.filter((w) => GROUP.some((g) => (g.workplaces as readonly string[]).includes(w.name)));
  expect(places.map((w) => w.name).sort()).toEqual(GROUP.flatMap((g) => g.workplaces).sort());
  for (const w of places) expect(w.branch, `${w.name}: its branch`).toBeTruthy();

  // 2. Two departments under each workplace, in one setup batch (setup applies at once).
  await json("/org-structure/batches", "POST", {
    ops: places.flatMap((w) => UNITS.map((u) => ({ op: "CREATE", name: `${w.name} ${u}`, workplace_id: w.id }))),
  }, 201, { "Idempotency-Key": crypto.randomUUID() });
  const allUnits = (await json<{ items: { id: string }[] }>("/org-units")).items;
  const units = places.flatMap((w) => UNITS.map((u) => {
    const found = allUnits.find((x) => nameOf(x) === `${w.name} ${u}`)!;
    expect(found, `${w.name} ${u}`).toBeTruthy();
    return { id: found.id, name: `${w.name} ${u}`, workplace: w.id };
  }));

  // 3. The roster through the import API (preview, dry run, apply bound to its digest), 250 rows a file.
  const inScope = places.find((w) => w.name === B_WORKPLACE)!;
  const rows = roster(units.map((u) => ({ name: u.name, workplace: u.workplace })), inScope.id);
  const imports = await importRoster(owner, token, rows);
  const people: Person[] = [];
  for (let offset = 0; ; offset += 200) {
    const page = await json<{ items: { id: string; employee_number?: string | null; name: string }[]; total: number }>(`/employees?limit=200&offset=${offset}`);
    for (const item of page.items) {
      const row = rows.find((r) => r.number === item.employee_number);
      if (row) people.push({ id: item.id, number: row.number, name: row.name, workplace: row.workplace, unit: units.find((u) => u.name === row.unit)!.id });
    }
    if (offset + 200 >= page.total) break;
  }
  expect(people).toHaveLength(TOTAL);

  // 4. The personas: a group admin who works at the head workplace (an approval step needs a person behind the
  // account), two local admins who work in persona B's workplace, and an employee account elsewhere that holds nothing
  // (a by-id target for accounts). One tenant role holds every grantable domain; only the grant's scope tells the
  // personas apart, so a leak is a scope fault, never a missing capability.
  const [opsUnit, supportUnit] = UNITS.map((u) => units.find((x) => x.name === `${B_WORKPLACE} ${u}`)!);
  const selfB = people.find((p) => p.unit === supportUnit!.id)!, selfBdept = people.find((p) => p.unit === opsUnit!.id)!;
  const [outsider, selfA, maker] = people.filter((p) => p.workplace === places.find((w) => w.name === first.workplaces[0])!.id);
  // The setup operator drafts the changes. Bind a separate person through the
  // sole operator flow before enrolling anyone else, as both sides of a decision
  // must resolve to distinct employees.
  await loadCatalog("ko");
  await go(owner, `/people/${maker!.id}?tab=access`);
  await owner.getByRole("textbox", { name: t("people.account.confirmName", { name: maker!.name }) }).fill(maker!.name);
  const binding = owner.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/users/me/employee-link");
  await owner.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("people.account.ownLink") }), exact: true }).click();
  expect((await binding).status()).toBe(201);
  await expect(owner.getByText(t("people.account.selfAttested"), { exact: true })).toBeVisible();
  const account = async (display_name: string, employee_id?: string) =>
    (await json<components["schemas"]["UserSummary"]>("/users", "POST", { display_name, employee_id, roles: [], branch_ids: [] }, 201, { "Idempotency-Key": crypto.randomUUID() })).id;
  const staff = people.filter(person => person.unit === opsUnit!.id && person !== selfBdept);
  const staffIds = {} as Record<typeof specialists[number], string>;
  const staffAccounts = {} as Record<typeof specialists[number], string>;
  for (const [index, who] of specialists.entries()) {
    const person = staff[index]!;
    staffIds[who] = person.id;
    staffAccounts[who] = await account(person.name, person.id);
  }
  const accounts = {
    ...staffAccounts,
    A: await account(selfA!.name, selfA!.id), B: await account(selfB.name, selfB.id), Bdept: await account(selfBdept.name, selfBdept.id),
    outside: await account(outsider!.name, outsider!.id),
  };
  const catalog = await json<components["schemas"]["AccessCatalog"]>("/access/catalog");
  const role = await json<components["schemas"]["AccessRole"]>("/access/roles", "POST", {
    name_ko: "Persona group role", status: "ACTIVE",
    lines: catalog.domains.filter((d) => d.grantable).map(({ domain, levels }) => ({ domain, levels })) as components["schemas"]["AccessRoleLineInput"][],
  }, 201);
  // Keep the broad A/B comparison above. Separate accounts exercise what each
  // job can see without adding other domains to make a screen work.
  const grants: components["schemas"]["AccessGrantOperation"][] = [];
  const profiles = {
    hr: [["hr_basic", "edit"], ["org", "view"], ["appointment", "edit"]],
    payroll: [["pay", "edit"]],
    manager: [["hr_basic", "view"], ["attendance", "view"]],
    approver: [["org", "approve"]],
    auditor: [["audit", "view"]],
  } as const;
  for (const who of specialists) {
    if (who === "employee") continue;
    const lines = profiles[who].map(([domain, level]) => {
      const offered = catalog.domains.find(d => d.domain === domain && d.grantable)?.levels ?? [];
      expect(offered, who + " " + domain).toContain(level);
      return { domain, levels: offered.filter(value => value === level || value === "view") };
    });
    const profile = await json<components["schemas"]["AccessRole"]>("/access/roles", "POST", {
      name_ko: "Persona " + who, status: "ACTIVE", lines,
    }, 201);
    grants.push({ op: "grant", account_id: accounts[who], role_id: profile.id, effective_in_setup: true,
      scope: who === "auditor" ? { kind: "TENANT", include_descendants: true }
        : who === "manager" ? { kind: "DEPARTMENT", node_id: opsUnit!.id, include_descendants: true }
        : { kind: "WORKPLACE", node_id: inScope.id, include_descendants: true } });
  }
  const preview = await json<components["schemas"]["AccessGrantPreview"]>("/access/grants/preview", "POST", {
    operations: [
      ...grants,
      { op: "grant", account_id: accounts.A, role_id: role.id, scope: { kind: "TENANT", include_descendants: true }, effective_in_setup: true },
      { op: "grant", account_id: accounts.B, role_id: role.id, scope: { kind: "WORKPLACE", node_id: inScope.id, include_descendants: true }, effective_in_setup: true },
      { op: "grant", account_id: accounts.Bdept, role_id: role.id, scope: { kind: "DEPARTMENT", node_id: opsUnit!.id, include_descendants: true }, effective_in_setup: true },
    ],
  } satisfies components["schemas"]["AccessGrantBatchRequest"], 200);
  expect(preview.refused).toBe(0);
  await json("/access/grants/apply", "POST", { receipt_id: preview.receipt_id, step_up: await stepUpAssertion(owner, api) }, 200, { "Idempotency-Key": crypto.randomUUID() });
  await activatePendingGrants(owner, token);
  let groupAdmin: Page | undefined;
  for (const who of ["A", "B", "Bdept", ...specialists] as const) {
    const { otp } = await json<components["schemas"]["AdminIssueOtpResponse"]>("/auth/admin/otp/issue", "POST", { user_id: accounts[who], step_up: await stepUpAssertion(owner, api) }, 200);
    const page = await firstSignIn(browser, otp, passkeyFile(who));
    if (who === "A") groupAdmin = page;
    else await page.context().close();
  }

  // 5. Operations start. The core world is kept before the operating month is seeded on it, so a seed step that
  // fails leaves the scope suite a world to run on.
  await owner.bringToFront();
  await startOperations(owner);
  const today = kstDate();
  const previous = new Date(Date.UTC(Number(today.slice(0, 4)), Number(today.slice(5, 7)) - 2, 1)).toISOString().slice(0, 7);
  const world: World = {
    vendor, slug: unique(slug),
    entities: GROUP.map((g) => ({ id: entityOf(g.entity).id, name: g.entity })),
    workplaces: places,
    units, people, accounts, self: { ...staffIds, A: selfA!.id, B: selfB.id, Bdept: selfBdept.id },
    scopes: { B: { workplace: inScope.id }, Bdept: { unit: opsUnit!.id } },
    month: today.slice(0, 7), attendanceMonth: previous, payroll: { runs: [] }, records: { imports }, seeded: [],
  };
  await keepPasskey("owner", owner);
  writeFileSync(WORLD, JSON.stringify(world, null, 2));
  if (!groupAdmin) throw new Error("The group administrator has no session");
  try {
    await seedOperations(owner, world, maker!.id, groupAdmin);
  } finally {
    await keepPasskey("A", groupAdmin);
    await groupAdmin.context().close();
  }
  world.seeded.push(`load-shedding retries: ${sheddingRetries.count}`);
  await keepPasskey("owner", owner);
  return world;
}

/** Roster rows imported through the import API (preview, dry run, apply bound to its digest), 250 rows a file. */
export async function importRoster(page: Page, token: () => string, rows: { number: string; name: string; unit: string; workplace?: string; hired: string }[]) {
  const sheet = "Persona roster";
  const runs: { id: string; workplace: string }[] = [];
  const headers = { authorization: token() };
  const post = async <T>(path: string, options: Parameters<Page["request"]["post"]>[1]) => {
    const response = await retried(() => page.request.post(`/api/v1${path}`, { headers, timeout: 120_000, ...options }));
    expect(response.status(), `${path}: ${await response.text()}`).toBe(200);
    return await response.json() as T;
  };
  for (let at = 0; at < rows.length; at += 250) {
    const batch = rows.slice(at, at + 250);
    const { run_id } = await post<{ run_id: string }>("/employees/import/preview", { multipart: {
      file: { name: `persona-${at}.xlsx`, mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", buffer: await rosterXlsx(sheet, batch.map((r) => [r.number, r.name, r.unit, "Staff", r.hired])) },
      mapping: JSON.stringify({ sheets: { [sheet]: { header_row: 1, columns: { A: "employee_number", B: "name", C: "org_unit", D: "position", E: "hire_date", F: "rrn" } } } }),
    } });
    const { dry_run_digest, unsettled_rows } = await post<{ dry_run_digest: string; unsettled_rows: number }>(`/employees/import/${run_id}/dry-run`, { data: { decisions: {} } });
    expect(unsettled_rows, `import ${at}: rows the dry run could not place`).toBe(0);
    const applied = await retried(() => page.request.post(`/api/v1/employees/import/${run_id}/apply`, { headers, timeout: 120_000, data: { dry_run_digest } }));
    if (applied.status() === 200) expect((await applied.json() as { inserted: number }).inserted).toBe(batch.length);
    else {
      // A repeat of an apply that landed under load is refused as already applied: the run's own state settles it.
      const run = await (await retried(() => page.request.get(`/api/v1/employee-import-runs/${run_id}`, { headers }))).json() as { status: string };
      expect(run.status, `import ${at}: apply answered ${applied.status()} ${await applied.text()}`).toBe("APPLIED");
    }
    runs.push({ id: run_id, workplace: [...new Set(batch.map((r) => r.workplace ?? ""))].join(",") });
  }
  return runs;
}

/** A record's name, at its top or in its current version (entities, workplaces and units keep it there). */
const nameOf = (x: object) => ((x as { name?: string }).name ?? (x as { current?: { name?: string } }).current?.name ?? "");

/** The first structured road address in an answer (a workplace's or a registration's). */
function findAddress(body: unknown): object | null {
  if (!body || typeof body !== "object") return null;
  if ("road_addr_part1" in body && "si_nm" in body) return body;
  for (const value of Object.values(body)) {
    const found = findAddress(value);
    if (found) return found;
  }
  return null;
}
