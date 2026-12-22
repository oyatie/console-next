import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import type { Checklist, ChecklistStep } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { SetupHome } from "./setup-home";
import { goLivePreviewQuery } from "../api";

const commands = vi.hoisted(() => ({ mutate: vi.fn() }));
vi.mock("../../../lib/react/command", async (original) => ({ ...(await original<typeof import("../../../lib/react/command")>()), useCommand: () => ({ mutate: commands.mutate, error: null, isPending: false }) }));
const preview = vi.hoisted(() => ({ items: [] as Array<{ code: string; remedy: string; records: Array<{ kind: string; id: string; legal_entity_id: string; name: string }> }>, enabled: false, refused: false }));
vi.mock("@tanstack/react-query", () => ({ useQueryClient: () => ({}), useQuery: (opts: { queryFn?: unknown; enabled?: boolean }) => {
  if (opts.queryFn === goLivePreviewQuery.queryFn) {
    preview.enabled = opts.enabled === true;
    return { data: { blockers: preview.items }, isError: preview.refused };
  }
  return { data: { items: [] }, isSuccess: true, isFetching: false };
} }));
beforeEach(() => { preview.items = [{ code: "terms_not_accepted", remedy: "accept_terms", records: [] }]; preview.enabled = false; preview.refused = false; });
beforeAll(() => loadCatalog("ko"));
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
const ready = { isPending: false, error: null, data: {}, refetch: () => undefined };
const render = (c: Checklist) => renderToStaticMarkup(<RouterContextProvider router={router}><SetupHome c={c} q={ready} title="할 일" titleId="home-title" /></RouterContextProvider>);

const step = (key: ChecklistStep["key"], canAct: boolean, needs: string, extra: Partial<ChecklistStep> = {}): ChecklistStep => ({
  key, group: "operations", state: "todo", action: "register", can_act: canAct, needs, skippable: false,
  counts: { entities: 1, workplaces: 1, units: 2, people: 2000, unplaced: 18, entity_unknown: 3 }, paths: ["one"], ...extra,
});
const checklist = (steps: ChecklistStep[]): Checklist => ({
  phase: "SETUP", go_live_at: null, done: 0, total: steps.length, steps,
  summary: { people: 2000, placed: 1982, unplaced: 18, entity_unknown: 3, progress: 0 },
});
/** The steps table's rows, in order, and the open step's pane. */
const rowsOf = (html: string) => [...html.matchAll(/<tr[^>]*data-step=""[^>]*>[\s\S]*?<\/tr>/g)].map((m) => m[0]);
const paneOf = (html: string) => html.match(/<aside[^>]*data-pane="record"[\s\S]*?<\/aside>/)?.[0] ?? "";
const ordered = () => [
  step("entity", true, "org::edit", { group: "company" }),
  step("workplace", true, "org::edit", { group: "company" }),
  step("org", true, "org::edit", { group: "company" }),
  step("people", true, "tenant_ops", { group: "operations" }),
  step("passkey", true, "own_account", { group: "operations", count: 1 }),
  step("employees", true, "hr_basic::edit", { group: "people" }),
  step("roles", true, "access::edit", { group: "operations" }),
  step("golive", true, "tenant_ops", { group: "people" }),
];

test("the steps are one table in the server's order, each with its area, state and owner, under one named progress", () => {
  const steps = ordered();
  steps[0]!.state = "attention";
  steps[3]!.state = "done";
  const html = render(checklist(steps));
  const rows = rowsOf(html);
  expect(rows.map((row) => row.match(/<strong>([^<]+)/)![1])).toEqual([
    "법인 등록", "사업장 등록", "조직 구성", "보안 연락처 · 핵심 인원", "다른 기기에 패스키 하나 더", "직원 등록", "역할 · 담당자 초대", "운영 시작",
  ]);
  expect(rows.map((row) => row.match(/data-state="([a-z]+)"/)![1])).toEqual(["attention", "todo", "todo", "done", "todo", "todo", "todo", "todo"]);
  // Progress counts real completion: the step with something to look at is not counted.
  expect(rows[5]).toContain(">직원<");
  expect(html).toContain('role="progressbar"');
  expect(html).toContain('aria-valuenow="1"');
  expect(html).toContain('aria-valuemax="8"');
  expect(html).toContain('aria-valuetext="1/8 완료"');
  expect(html).toContain('href="/org/history"');
  expect(html).not.toContain("<h3");
  // One jump to each step from the progress band, named with its number, title and state.
  expect(html.match(/<button[^>]*aria-label="\d+ [^"]+ · [^"]+"/g)).toHaveLength(8);
});

test.each([0, 1, 2, 3, 4, 5, 6, 7])("only the open step %i has a primary action, in its row alone", (current) => {
  const steps = ordered().map((s, i) => ({ ...s, state: i < current ? "done" as const : s.state }));
  const html = render(checklist(steps));
  const rows = rowsOf(html);
  expect(rows[current]).toContain('aria-current="step"');
  expect(rows.join("").match(/btn--primary/g)?.length ?? 0).toBeLessThanOrEqual(1);
  expect(rows.filter((row) => row.includes('aria-current="step"'))).toHaveLength(1);
  // Done steps are quiet: nothing left to press on them.
  for (const row of rows.slice(0, current)) expect(row).not.toMatch(/class="btn/);
  expect(paneOf(html)).toContain(t(`setup.step.${steps[current]!.key}` as Parameters<typeof t>[0]));
  // On the desk the pane sits beside its row, so it never draws the row's action a second time.
  expect(paneOf(html)).not.toContain("btn--primary");
});

test("the open step's pane gives its owner, its other ways and its skip, and cites no law", () => {
  const html = render(checklist([step("employees", true, "hr_basic::edit", { skippable: true })]));
  const pane = paneOf(html);
  expect(pane).not.toContain("근로기준법");
  expect(pane).toContain("인사 정보 등록·수정 권한");
  for (const href of ["/people/import", "/people/import?mode=sheet"]) expect(pane).toContain(`href="${href}"`);
  // The step's own action stays in its row beside the pane.
  expect(pane).not.toContain('href="/people/new"');
  expect(rowsOf(html)[0]).toContain('href="/people/new"');
  expect(pane).toContain(t("setup.skip.employees"));
  expect(rowsOf(html)[0]).not.toContain(t("setup.skip.employees"));
  expect(commands.mutate).not.toHaveBeenCalled();
});

test("the optional overtime step reads as attention and keeps its skip until done", () => {
  const overtime = step("overtime", true, "attendance::approve", { action: "confirm_overtime_rule", skippable: true, state: "attention" });
  const html = render(checklist([overtime]));
  expect(html).toContain(t("setup.step.overtime"));
  expect(html).toContain(t("setup.permission.attendance::approve"));
  expect(html).toContain('href="/settings/overtime"');
  expect(html).toContain(t("setup.skip.overtime"));
  const denied = render(checklist([{ ...overtime, can_act: false }]));
  expect(denied).not.toContain('href="/settings/overtime"');
  expect(denied).not.toContain(t("setup.skip.overtime"));
});

test("an unknown step key stays readable without a guessed action", () => {
  const html = render(checklist([step("future_step" as ChecklistStep["key"], true, "tenant_ops")]));
  const row = rowsOf(html)[0]!;
  expect(row).toContain("future_step");
  expect(row).not.toContain("href=");
  expect(html).not.toContain("setup.step.future_step");
});

test("an employees-only setup grant keeps other steps readable with who can do them and no write action", () => {
  const html = render(checklist([
    step("entity", false, "org::edit", { state: "done" }), step("employees", true, "hr_basic::edit"),
    step("roles", false, "access::edit"), step("golive", false, "tenant_ops"),
  ]));
  const rows = rowsOf(html);
  expect(html).toContain('href="/people/new"');
  expect(html).not.toContain('href="/org/entities/new"');
  expect(html).not.toContain('href="/access/roles/new"');
  expect(html).not.toContain('href="/setup/go-live"');
  expect(html).not.toContain('href="/org/history"');
  // Colour only for what needs a person: a finished step another role owns is quiet, an unfinished one names the need.
  expect(rows[0]).not.toContain("chip--warn");
  expect(rows[0]).toContain("조직 등록·수정 권한");
  expect(rows[2]).toContain("chip--warn");
  expect(rows[2]).toContain("권한 등록·수정 권한 필요");
  expect(rows[3]).toContain("운영 계정 필요");
  expect(rows[1]).toContain("미배치 18 · 법인 미정 3");
});

test("the status bar counts locked steps only when there are some", () => {
  expect(t("uiSetupRail.status.remaining", { count: 7, locked: 0 })).toBe("남은 7단계");
  expect(t("uiSetupRail.status.remaining", { count: 3, locked: 2 })).toBe("남은 3단계 중 잠김 2");
});

test("an optional role step offers its actions and skip without explaining itself", () => {
  const html = render(checklist([step("roles", true, "access::edit", { skippable: true, state: "attention" })]));
  expect(html).toContain("역할 추가");
  expect(html).toContain("담당자 초대");
  expect(html).not.toContain("운영 시작부터 적용됩니다");
  expect(html).not.toContain("운영 시작 후에도 운영 계정 혼자 처리합니다");
  expect(html).toContain(t("setup.skip.roles"));
});

test("every step keeps its way in: registration, imports, passkey recovery and the go-live preview", () => {
  const steps = [
    step("entity", true, "org::edit"), step("workplace", true, "org::edit"), step("org", true, "org::edit"),
    step("passkey", true, "own_account", { count: 1 }), step("employees", true, "hr_basic::edit", { skippable: true }),
    step("roles", true, "access::edit", { skippable: true }), step("golive", true, "tenant_ops", { state: "blocked", remedy: "accept_terms" }),
  ];
  const html = steps.map(s => render(checklist([s]))).join("");
  for (const href of ["/org/entities/new", "/org/entities", "/org", "/org/paste", "/org/import", "/people/new", "/people/import", "/access/roles/new", "/setup/go-live",
    "/org/entities/bulk?mode=paste", "/org/entities/bulk?mode=import", "/people/import?mode=sheet"]) expect(html, href).toContain(`href="${href}"`);
  for (const text of ["법인 등록", "사업장 등록", "직원은 나중에", "패스키", "조직 시트 내려받기"]) expect(html, text).toContain(text);
  // The org step cannot be skipped (the server never offers it), so no one-way "without departments" press is drawn.
  expect(html).not.toContain(t("setup.skip.org"));
});

test("figures stand without citations or explanations", () => {
  const html = render(checklist([step("entity", true, "org::edit")]));
  expect(html).not.toContain("근로기준법 제41조");
  expect(html).toContain(">2,000</dd>");
  expect(html).not.toContain("운영을 시작하기 전까지는");
  expect(html).not.toMatch(/<p[\s>]/);
});

test("a finished step says what it holds", () => {
  const row = rowsOf(render(checklist([step("org", true, "org::edit", { state: "done", counts: { entities: 1, workplaces: 1, units: 96, people: 0, unplaced: 0, entity_unknown: 0 } })])))[0]!;
  expect(row).toContain("부서 96개");
});

test("the placement remedy and the department gap each have one control in their row", () => {
  const placement = rowsOf(render(checklist([step("employees", true, "hr_basic::edit", { state: "attention", remedy: "place_people" })])))[0]!;
  expect(placement.match(/href="\/people\/unplaced"/g)).toHaveLength(1);
  const row = rowsOf(render(checklist([step("org", true, "org::edit", { state: "attention", remedy: "assign_department", count: 3 })])))[0]!;
  expect(row).toContain("부서 없는 직원 3명");
  expect(row.match(/href="\/people\?review=department"/g)).toHaveLength(1);
});

test.each(["create_legal_entity", "create_workplace"])("a prerequisite %s leaves the blocked step quiet", (remedy) => {
  const html = render(checklist([step("entity", true, "org::edit"), step("workplace", true, "org::edit", { state: "blocked", remedy })]));
  const blocked = rowsOf(html)[1]!;
  expect(blocked).toContain(remedy === "create_legal_entity" ? "대기 · 법인 등록 후" : "대기 · 사업장 등록 후");
  expect(blocked).not.toContain("href=");
});

test("a blocked go-live opens its preview, where what holds it is fixed, with no disabled start", () => {
  const html = render(checklist([step("golive", true, "tenant_ops", { state: "blocked", remedy: "accept_terms", count: 2 })]));
  const row = rowsOf(html)[0]!;
  expect(row).toContain("시작 전에 할 일 2건을 마치면 시작할 수 있습니다");
  expect(row).toContain('href="/setup/go-live"');
  expect(html).not.toContain('aria-disabled="true"');
  expect(paneOf(html)).toContain("이용약관 동의");
});

test("a required entity registration shows its fix instead of another entity form", () => {
  const row = rowsOf(render(checklist([
    step("entity", true, "org::edit", { state: "todo", action: "add_registration", remedy: "add_registration", count: 1 }),
  ])))[0]!;
  expect(row).toContain(">필요<");
  expect(row).toContain("법인에 사업자등록을 추가합니다");
  expect(row).toContain("사업자등록 추가");
  expect(row).toContain('href="/org/entities"');
  expect(row).not.toContain('href="/org/entities/new"');
  expect(row.match(/btn--primary/g)).toHaveLength(1);
});

test.each([3, 7])("go-live lists up to five of %i preview blockers with direct record fixes", (count) => {
  preview.items = Array.from({ length: count }, (_, i) => ({ code: i === 0 ? "future_refusal" : "workplace_incomplete", remedy: "complete_workplace", records: [{ kind: "workplace", id: `wp-${i}`, legal_entity_id: `entity-${i}`, name: `사업장 ${i}` }] }));
  const html = render(checklist([step("workplace", true, "org::edit", { state: "done", action: "create_primary_workplace" }), step("golive", true, "tenant_ops", { state: "blocked", count })]));
  expect(preview.enabled).toBe(true);
  expect(html.match(/data-setup-blocker=/g)).toHaveLength(Math.min(5, count));
  expect(html).toContain('href="/org/entities/entity-0?wp=wp-0"');
  expect(html).not.toContain("future_refusal");
  if (count > 5) expect(html).toContain("2건 더 보기");
});

test.each([false, true])("a refused or unavailable preview keeps only the go-live count (can act=%s)", (canAct) => {
  preview.items = [{ code: "no_legal_entity", remedy: "create_legal_entity", records: [] }];
  preview.refused = true;
  const html = render(checklist([step("golive", canAct, "tenant_ops", { state: "blocked", count: 3, remedy: "unknown_refusal" })]));
  expect(preview.enabled).toBe(canAct);
  expect(html).toContain("시작 전에 할 일 3건");
  expect(html).not.toContain("data-setup-blocker");
  expect(html).not.toContain("unknown_refusal");
  expect(rowsOf(html)[0]!.includes('href="/setup/go-live"')).toBe(canAct);
  expect(html).not.toContain('role="alert"');
});

test.each(["todo", "done"] as const)("go-live %s does not read a cached preview", (state) => {
  preview.items = [{ code: "no_legal_entity", remedy: "create_legal_entity", records: [] }];
  const html = render(checklist([step("golive", true, "tenant_ops", { state })]));
  expect(preview.enabled).toBe(false);
  expect(html).not.toContain("data-setup-blocker");
});

test("fresh Home has no alert or danger tone and keeps go-live visible", () => {
  const html = render(checklist([step("entity", true, "org::edit"), step("golive", true, "tenant_ops", { state: "blocked", count: 3 })]));
  expect(html).toContain("운영 시작");
  expect(html).not.toMatch(/role="alert"|chip--danger|btn--danger/);
});

test("a blocker counting many employees offers its one bulk fix", () => {
  preview.items = [{ code: "entity_unknown_people", remedy: "assign_department", records: Array.from({ length: 2000 }, (_, i) => ({ kind: "employee", id: `employee-${i}`, legal_entity_id: "entity", name: `직원 ${i}` })) }];
  const html = render(checklist([step("golive", true, "tenant_ops", { state: "blocked", count: 1 })]));
  expect(html.match(/href="\/people\?review=department"/g)).toHaveLength(1);
});

test("a blocked step without permission has no remedy, open or not", () => {
  const html = render(checklist([step("org", false, "org::edit", { state: "blocked", remedy: "add_department" }), step("entity", true, "org::edit")]));
  const row = rowsOf(html)[0]!;
  expect(row).toContain('aria-current="step"');
  expect(row).toContain("조직 등록·수정 권한 필요");
  expect(row).not.toContain("href=");
  expect(paneOf(html)).not.toContain('href="/org"');
});

test.each([
  ["entity", "register_legal_entity", "create_legal_entity"],
  ["workplace", "create_primary_workplace", "create_workplace"],
  ["org", "add_department", "add_department"],
] as const)("go-live names the %s prerequisite without repeating its step action", (key, action, remedy) => {
  preview.items = [{ code: "no_legal_entity", remedy, records: [] }];
  const steps = [step(key, true, "org::edit", { action, state: "done" }), step("golive", true, "tenant_ops", { state: "blocked", count: 1 })];
  const pane = paneOf(render(checklist(steps)));
  expect(pane).toContain("data-setup-blocker");
  expect(pane).toContain("등록된 법인이 없습니다");
  expect(pane.match(/<li[^>]*data-setup-blocker[\s\S]*?<\/li>/)![0]).not.toContain("href=");
});

test("an uncatalogued step remedy never exposes its refusal code", () => {
  expect(render(checklist([step("org", true, "org::edit", { state: "blocked", remedy: "future_refusal" })]))).not.toContain("future_refusal");
});

// A roster import creates the legal entities and workplaces it names: before any workplace, the step's way in is the import, never a wait.
test("the employees step with no workplace yet opens on the import and never reads as blocked", () => {
  const html = render(checklist([step("employees", true, "hr_basic::edit", { action: "import_roster" })]));
  expect(rowsOf(html)[0]).toContain('href="/people/import"');
  expect(html).not.toContain('href="/people/new"');
  expect(html).not.toContain(t("setup.waiting", { step: t("setup.step.workplace") }));
});
