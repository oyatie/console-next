import { expect, test } from "vitest";
import { approveWord, autoView, diffLines, domainGroup, effective, fromLines, groupSellableDomains, idleAt, isEmpty, isRoutedApproval, LEVELS, liveColumns, liveLevels, namesPeople, opened, rulesFor, sellable, toggle, toLines } from "./grid";
import type { ScopeKind } from "./scope";

/** Catalog rows that offer every level, in the given order. */
const rows = (...domains: string[]) => domains.map((domain) => ({ domain, levels: LEVELS }));

test("any level beyond 조회 includes 조회 automatically", () => {
  expect(effective(["edit"])).toEqual(["view", "edit"]);
  expect(effective(["export", "approve"])).toEqual(["view", "approve", "export"]);
  expect(effective(["view"])).toEqual(["view"]);
  expect(effective([])).toEqual([]);
  expect(autoView(["edit"])).toBe(true);
  expect(autoView(["view", "edit"])).toBe(false);
  expect(autoView([])).toBe(false);
});

// A row the editor hides (no screen yet) still saves back as stored: view goes out only where the domain offers it.
test("a hidden line whose domain offers no view saves back unchanged beside an edited one", () => {
  const cat = [...rows("hr_basic"), { domain: "todo_request", levels: ["edit"] as const }];
  const grid = toggle(fromLines([{ domain: "todo_request", levels: ["edit"] }, { domain: "hr_basic", levels: ["view"] }]), "hr_basic", "edit");
  expect(toLines(grid, cat)).toEqual([{ domain: "hr_basic", levels: ["view", "edit"] }, { domain: "todo_request", levels: ["edit"] }]);
  expect(effective(["approve"], ["approve"])).toEqual(["approve"]);
});

test("toggling flips one cell; pressing an automatic 조회 clears the row", () => {
  let g = toggle({}, "hr_basic", "edit");
  expect(g).toEqual({ hr_basic: ["edit"] });
  g = toggle(g, "hr_basic", "export");
  expect(g).toEqual({ hr_basic: ["edit", "export"] });
  expect(toggle(g, "hr_basic", "view")).toEqual({});
  expect(toggle(toggle({}, "org", "view"), "org", "view")).toEqual({});
  expect(toggle(g, "hr_basic", "edit")).toEqual({ hr_basic: ["export"] });
});

test("lines go out in catalog order with effective levels and read back to the same grid", () => {
  const g = { org: ["view"], hr_basic: ["edit"] } as const;
  const lines = toLines(g, rows("hr_basic", "org", "exit"));
  expect(lines).toEqual([{ domain: "hr_basic", levels: ["view", "edit"] }, { domain: "org", levels: ["view"] }]);
  expect(fromLines(lines)).toEqual(g);
  expect(isEmpty({})).toBe(true);
  expect(isEmpty(g)).toBe(false);
});

// regression (governance-17): the grid sold 결재 on 14 domains and permissions for domains with no screen.
test("only levels with an operation are offered, and screenless domains are not sold", () => {
  const d = (domain: string, levels: ("view" | "edit" | "approve" | "export")[], ops: ("view" | "edit" | "approve" | "export")[]) =>
    ({ domain, grantable: true, levels, operations: ops.map((level) => ({ level })) });
  const hr = d("hr_basic", ["view", "edit", "approve", "export"], ["view", "edit", "edit"]);
  const attendance = d("attendance", ["view", "edit", "approve"], ["edit"]);
  const pay = d("pay", ["view", "edit", "approve"], ["view", "edit"]);
  const bank = d("bank", ["view", "edit"], []);
  const org = d("org", ["view", "edit", "approve", "export"], ["view", "edit", "approve"]);
  expect(liveLevels(hr)).toEqual(["view", "edit"]);
  expect(liveLevels(attendance)).toEqual(["view", "edit"]);
  expect([hr, pay, bank, org].filter((x) => sellable(x)).map((x) => x.domain)).toEqual(["hr_basic", "pay", "org"]);
  expect(liveColumns([hr, pay, bank])).toEqual(["view", "edit"]);
  expect(liveColumns([hr, org])).toEqual(["view", "edit", "approve"]);
});

const op = (domain: string, levels: ("view" | "edit" | "approve" | "export")[]) => ({ domain, grantable: true, levels: ["view", "edit", "approve", "export"] as ("view" | "edit" | "approve" | "export")[], operations: levels.map((level) => ({ level })) });

test("catalogued approval authority can be configured before routing is enabled", () => {
  const org = op("org", ["view", "edit", "approve"]);
  expect(liveLevels(org, new Set())).toContain("approve");
  expect(liveLevels(org, new Set())).toEqual(liveLevels(org, new Set(["org_structure"])));
});

// Routing controls execution; stored authority must survive a routing change.
test("조직's catalogued approve is offered before and after routing; 퇴직 확인 and 예외·정정 결정 always, worded as such", () => {
  const org = op("org", ["view", "edit", "approve"]);
  const exit = op("exit", ["edit", "approve"]);
  const exceptions = op("exceptions", ["edit", "approve"]);
  const none = new Set<string>();
  expect(liveLevels(org, none)).toEqual(["view", "edit", "approve"]);
  // The HQ 확인 is still a capability the server asks for: never hidden (a tenant could not finish an exit otherwise).
  expect(liveLevels(exit, none)).toEqual(["view", "edit", "approve"]);
  expect(liveLevels(exceptions, none)).toEqual(["view", "edit", "approve"]);
  expect(liveLevels(org, new Set(["org_structure"]))).toEqual(["view", "edit", "approve"]);
  expect([approveWord("exit", none), approveWord("exceptions", none), approveWord("exit", new Set(["exit"]))]).toEqual(["confirm", "decide", "routed"]);
  expect(isRoutedApproval("exceptions", new Set(["org_structure"]))).toBe(false);
});

// regression (governance-04): permissions need both a screen and a tagged operation.
test("export is a column once an operation carries it; screenless domains move to not yet", () => {
  const hr = op("hr_basic", ["view", "edit", "export"]);
  expect(liveColumns([hr], new Set())).toEqual(["view", "edit", "export"]);
  expect(sellable(op("notice", ["view", "edit"]), new Set())).toBe(false);
  for (const domain of ["audit", "settings", "retention"]) {
    expect(sellable(op(domain, ["view"]), new Set())).toBe(true);
    expect(liveLevels(op(domain, ["view"]), new Set())).toEqual(["view"]);
    expect(sellable(op(domain, []), new Set())).toBe(false);
  }
});

// Evaluation has its screens: a role can hold reading and running cycles. Reviewing is no level, since enrollment names the reviewer.
test("evaluation is offered with the levels its operations carry", () => {
  const evaluation = op("evaluation", ["view", "edit"]);
  expect(sellable(evaluation, new Set())).toBe(true);
  expect(liveLevels(evaluation, new Set())).toEqual(["view", "edit"]);
  expect(liveColumns([evaluation], new Set())).toEqual(["view", "edit"]);
});

test("payroll and sensitive clearance offer only server-catalogued levels and round-trip separately", () => {
  for (const domain of ["pay", "sensitive"]) {
    const offered = op(domain, ["view", "edit"]);
    expect(sellable(offered)).toBe(true);
    expect(liveLevels(offered)).toEqual(["view", "edit"]);
    expect(sellable(op(domain, []))).toBe(false);
    expect(sellable({ ...offered, grantable: false })).toBe(false);
  }
  expect(toLines(toggle({}, "pay", "edit"), rows("pay", "sensitive"))).toEqual([
    { domain: "pay", levels: ["view", "edit"] },
  ]);
  const lines = toLines(toggle(toggle({}, "pay", "view"), "sensitive", "edit"), rows("pay", "sensitive"));
  expect(fromLines(lines)).toEqual({ pay: ["view"], sensitive: ["edit"] });
});

test("a held role's edit names what each domain gains and loses", () => {
  expect(diffLines({ hr_basic: ["edit"], org: ["view"] }, { hr_basic: ["edit", "export"] }, ["org", "hr_basic"])).toEqual([
    { domain: "org", added: [], removed: ["view"] },
    { domain: "hr_basic", added: ["export"], removed: [] },
  ]);
});

const CORE_DOMAINS = [
  "org", "hr_basic", "appointment", "exit", "attendance", "leave", "pay", "bank", "evaluation", "discipline", "sensitive",
  "documents", "notice", "access", "audit", "integrity", "settings", "exceptions", "retention", "tenant",
  "support_access", "todo_request",
] as const;

const OUT_OF_SCOPE_DOMAINS = [
  "consulting", "consulting_actions", "inspection_scheduling", "inspection_rounds",
  "equipment_register", "equipment_import", "equipment_ledger", "equipment_quotes", "rental_observation",
  "rental_registration", "rental_quoting", "rental_approval", "rental_delivery", "rental_inspection",
  "rental_assessment", "rental_disposition", "order_read", "order_intake", "order_assignment", "order_work",
  "order_target", "order_review", "plan_request", "plan_review",
] as const;

test("in-scope domains including integrity and leave map to named categories while out-of-scope and unknown domains fall back to other", () => {
  expect(CORE_DOMAINS.length + OUT_OF_SCOPE_DOMAINS.length).toBe(46);
  for (const domain of CORE_DOMAINS) {
    expect(domainGroup(domain)).not.toBe("other");
  }
  expect(domainGroup("leave")).toBe("attendance_leave");
  expect(domainGroup("integrity")).toBe("governance");
  for (const domain of OUT_OF_SCOPE_DOMAINS) {
    expect(domainGroup(domain)).toBe("other");
  }
  expect(domainGroup("future_module_domain")).toBe("other");
});

test("sensitive field categories default to none assigned and leave approve grants without hr_basic", () => {
  const catalog = [...CORE_DOMAINS, ...OUT_OF_SCOPE_DOMAINS].map((domain) =>
    domain === "leave"
      ? { domain, levels: ["approve"] as const }
      : { domain, levels: LEVELS },
  );
  const emptyGrid = fromLines([]);
  expect(emptyGrid).toEqual({});
  expect(toLines(emptyGrid, catalog)).toEqual([]);
  expect(emptyGrid.sensitive).toBeUndefined();

  const leaveOnly = toggle(emptyGrid, "leave", "approve");
  expect(toLines(leaveOnly, catalog)).toEqual([{ domain: "leave", levels: ["approve"] }]);
  expect(leaveOnly.hr_basic).toBeUndefined();
  expect(leaveOnly.sensitive).toBeUndefined();
});

test("groupSellableDomains filters by search text and granted-only mode while preserving in-scope category order", () => {
  const catalog = [...CORE_DOMAINS, ...OUT_OF_SCOPE_DOMAINS, "future_custom"].map((domain) => op(domain, ["view", "edit"]));
  // Without integrity-findings released, integrity behaves as a screenless domain (hidden from the role editor).
  const defaultGroups = groupSellableDomains(catalog, undefined);
  expect(defaultGroups.reduce((sum, g) => sum + g.domains.length, 0)).toBe(44);
  expect(defaultGroups.flatMap((g) => g.domains.map((d) => d.domain))).not.toContain("integrity");
  expect(sellable(op("integrity", ["view", "approve"]), undefined)).toBe(false);

  const releases = new Set(["integrity-findings"]);
  expect(sellable(op("integrity", ["view", "approve"]), undefined, releases)).toBe(true);
  const allGroups = groupSellableDomains(catalog, undefined, { releases });
  expect(allGroups.map((g) => g.id)).toEqual([
    "org_hr", "attendance_leave", "payroll_finance", "governance", "other",
  ]);
  // Screenless domains (notice, todo_request) stay excluded while integrity appears once released.
  expect(allGroups.reduce((sum, g) => sum + g.domains.length, 0)).toBe(45);
  expect(allGroups.at(-1)?.domains.map((d) => d.domain)).toContain("future_custom");
  expect(allGroups.at(-1)?.domains.map((d) => d.domain)).toContain("order_review");
  expect(allGroups.at(-1)?.domains.map((d) => d.domain)).toContain("rental_disposition");

  const byCode = groupSellableDomains(catalog, undefined, { query: "INTEGRITY", releases });
  expect(byCode).toHaveLength(1);
  expect(byCode[0]?.id).toBe("governance");
  expect(byCode[0]?.domains.map((d) => d.domain)).toEqual(["integrity"]);

  const byText = groupSellableDomains(catalog, undefined, {
    query: "anomaly",
    textFor: (d) => (d === "integrity" ? "Integrity review anomaly findings" : d),
    releases,
  });
  expect(byText.map((g) => g.domains.map((d) => d.domain))).toEqual([["integrity"]]);

  const granted = groupSellableDomains(catalog, undefined, {
    grantedOnly: true,
    value: { pay: ["view"], integrity: ["edit"] },
    releases,
  });
  expect(granted.map((g) => ({ id: g.id, domains: g.domains.map((d) => d.domain) }))).toEqual([
    { id: "payroll_finance", domains: ["pay"] },
    { id: "governance", domains: ["integrity"] },
  ]);
});

const EVERY = ["TENANT", "LEGAL_ENTITY", "WORKPLACE", "DEPARTMENT"] as const;
const served = (domain: string, at: Partial<Record<(typeof LEVELS)[number], readonly ScopeKind[]>>) =>
  ({ domain, grantable: true, levels: LEVELS, operations: [], enforced: LEVELS.filter((l) => at[l]).map((level) => ({ level, scope_kinds: at[level]! })) });

test("the server's list alone decides what a role is offered", () => {
  const bank = served("bank", { view: EVERY, edit: EVERY, export: EVERY });
  const appointment = served("appointment", { edit: EVERY });
  expect(liveLevels(bank)).toEqual(["view", "edit", "export"]);
  expect(sellable(served("support_access", { approve: ["TENANT"] }))).toBe(true);
  // A domain with doors and no row in the list, or a module the customer does not have.
  expect(sellable({ ...served("equipment_register", {}), operations: [{ level: "edit" }] })).toBe(false);
  expect(liveColumns([bank, appointment])).toEqual(["view", "edit", "export"]);
  // View comes along on the wire and opens nothing here, so the summary does not promise it.
  expect(opened(appointment, ["edit"])).toEqual(["edit"]);
  expect(opened(bank, ["edit"])).toEqual(["view", "edit"]);
});

test("a grant is offered the scope kinds where the role opens something, and names what stays without effect there", () => {
  const domains = [served("pay", { view: EVERY, edit: ["TENANT", "LEGAL_ENTITY"] }), served("tenant", { approve: ["TENANT"] }), served("appointment", { edit: EVERY })];
  const rules = EVERY.map((kind) => ({ kind }));
  const kinds = (lines: Parameters<typeof rulesFor>[1]) => rulesFor(rules, lines, domains).map((r) => r.kind);
  const pay = [{ domain: "pay", levels: ["view", "edit"] as const }];
  const start = [{ domain: "tenant", levels: ["approve"] as const }];
  expect(kinds(start)).toEqual(["TENANT"]);
  expect(kinds([...pay, ...start])).toEqual([...EVERY]);
  expect(kinds(undefined)).toEqual([...EVERY]);
  expect(idleAt([...pay, ...start], domains, "WORKPLACE")).toEqual([{ domain: "pay", levels: ["edit"] }, { domain: "tenant", levels: ["approve"] }]);
  expect(idleAt([{ domain: "appointment", levels: ["view", "edit"] }], domains, "DEPARTMENT")).toEqual([]);
  // A server that sends no list says nothing about it.
  const silent = [{ domain: "pay" }];
  expect(rulesFor(rules, pay, silent)).toEqual(rules);
  expect(idleAt(pay, silent, "DEPARTMENT")).toEqual([]);
});

test("a role that works on people without reading their records says it names them", () => {
  const line = (domain: string, ...levels: (typeof LEVELS)[number][]) => ({ domain, levels });
  for (const domain of ["exit", "bank", "appointment"]) expect(namesPeople([line(domain, "view", "edit")]), domain).toBe(true);
  expect(namesPeople([line("exit", "view")])).toBe(true);
  // Reading appointments alone names nobody, nor does a line about hours or pay; the directory names everyone anyway.
  expect(namesPeople([line("appointment", "view"), line("attendance", "edit"), line("pay", "view")])).toBe(false);
  expect(namesPeople([line("exit", "view", "edit"), line("hr_basic", "view")])).toBe(false);
});
