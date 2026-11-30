import { expect, test } from "vitest";
import { approveWord, autoView, diffLines, effective, fromLines, isEmpty, isRoutedApproval, LEVELS, liveColumns, liveLevels, sellable, toggle, toLines } from "./grid";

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

test("ROL-M2: a held role's edit names what each domain gains and loses", () => {
  expect(diffLines({ hr_basic: ["edit"], org: ["view"] }, { hr_basic: ["edit", "export"] }, ["org", "hr_basic"])).toEqual([
    { domain: "org", added: [], removed: ["view"] },
    { domain: "hr_basic", added: ["export"], removed: [] },
  ]);
});
