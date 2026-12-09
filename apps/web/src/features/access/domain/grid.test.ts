import { expect, test } from "vitest";
import { approveWord, autoView, diffLines, domainGroup, effective, fromLines, groupSellableDomains, isEmpty, isRoutedApproval, LEVELS, liveColumns, liveLevels, sellable, toggle, toLines } from "./grid";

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

const ALL_46_DOMAINS = [
  "org", "hr_basic", "appointment", "exit", "attendance", "leave", "pay", "bank", "evaluation", "discipline", "sensitive",
  "documents", "notice", "access", "audit", "integrity", "settings", "exceptions", "retention", "tenant",
  "support_access", "todo_request", "consulting", "consulting_actions", "inspection_scheduling", "inspection_rounds",
  "equipment_register", "equipment_import", "equipment_ledger", "equipment_quotes", "rental_observation",
  "rental_registration", "rental_quoting", "rental_approval", "rental_delivery", "rental_inspection",
  "rental_assessment", "rental_disposition", "order_read", "order_intake", "order_assignment", "order_work",
  "order_target", "order_review", "plan_request", "plan_review",
] as const;

test("every known domain including leave and integrity maps to a named category and unknown domains fall back to other", () => {
  expect(ALL_46_DOMAINS).toHaveLength(46);
  for (const domain of ALL_46_DOMAINS) {
    expect(domainGroup(domain)).not.toBe("other");
  }
  expect(domainGroup("leave")).toBe("attendance_leave");
  expect(domainGroup("integrity")).toBe("governance");
  expect(domainGroup("rental_disposition")).toBe("equipment_rental");
  expect(domainGroup("order_review")).toBe("work_ops");
  expect(domainGroup("future_module_domain")).toBe("other");
});

test("sensitive field categories default to none assigned and leave approve grants without hr_basic", () => {
  const catalog = [...ALL_46_DOMAINS].map((domain) =>
    domain === "leave"
      ? { domain, levels: ["approve"] as const }
      : { domain, levels: LEVELS },
  );
  // A fresh role starts with zero sensitive clearances or domains assigned by default.
  const emptyGrid = fromLines([]);
  expect(emptyGrid).toEqual({});
  expect(toLines(emptyGrid, catalog)).toEqual([]);
  expect(emptyGrid.sensitive).toBeUndefined();

  // Delegating leave approval produces only leave::approve without hr_basic or sensitive clearances.
  const leaveOnly = toggle(emptyGrid, "leave", "approve");
  expect(toLines(leaveOnly, catalog)).toEqual([{ domain: "leave", levels: ["approve"] }]);
  expect(leaveOnly.hr_basic).toBeUndefined();
  expect(leaveOnly.sensitive).toBeUndefined();
});

test("groupSellableDomains filters by search text and granted-only mode while preserving category order", () => {
  const catalog = [...ALL_46_DOMAINS, "future_custom"].map((domain) => op(domain, ["view", "edit"]));
  const allGroups = groupSellableDomains(catalog, undefined);
  expect(allGroups.map((g) => g.id)).toEqual([
    "org_hr", "attendance_leave", "payroll_finance", "governance", "work_ops", "equipment_rental", "other",
  ]);
  // Screenless domains (notice, todo_request) are excluded while future_custom stays selectable in other.
  expect(allGroups.reduce((sum, g) => sum + g.domains.length, 0)).toBe(45);
  expect(allGroups.at(-1)?.domains.map((d) => d.domain)).toEqual(["future_custom"]);

  const byCode = groupSellableDomains(catalog, undefined, { query: "INTEGRITY" });
  expect(byCode).toHaveLength(1);
  expect(byCode[0]?.id).toBe("governance");
  expect(byCode[0]?.domains.map((d) => d.domain)).toEqual(["integrity"]);

  const byText = groupSellableDomains(catalog, undefined, {
    query: "anomaly",
    textFor: (d) => (d === "integrity" ? "Integrity review anomaly findings" : d),
  });
  expect(byText.map((g) => g.domains.map((d) => d.domain))).toEqual([["integrity"]]);

  const granted = groupSellableDomains(catalog, undefined, {
    grantedOnly: true,
    value: { pay: ["view"], integrity: ["edit"] },
  });
  expect(granted.map((g) => ({ id: g.id, domains: g.domains.map((d) => d.domain) }))).toEqual([
    { id: "payroll_finance", domains: ["pay"] },
    { id: "governance", domains: ["integrity"] },
  ]);
});
