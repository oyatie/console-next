// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement, type ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { AccessCatalogDomain } from "../api";
import type { Chosen } from "../domain/grid";
import { recordsOpen } from "../present";
import { PermissionGrid } from "./permission-grid";

beforeAll(() => loadCatalog("ko"));

test("matrix cells are labelled checkboxes, including implied view, without a roadmap footnote", () => {
  const html = renderToStaticMarkup(<PermissionGrid domains={[
    { domain: "hr_basic", grantable: true, levels: ["view", "edit"], operations: [{ operation: "edit", level: "edit" }] },
    { domain: "pay", grantable: true, levels: ["view"], operations: [] },
  ]} value={{ hr_basic: ["edit"] }} routed={new Set()} onChange={() => {}} />);
  expect(html.match(/type="checkbox"/g)).toHaveLength(2);
  expect(html.match(/checked=""/g)).toHaveLength(2);
  expect(html).toContain(t("access.grid.auto"));
  expect(html).not.toContain("aria-pressed");
  expect(html).not.toContain("아직 없음");
  const labels = html.match(/<label class="check">.*?<\/label>/g)!;
  expect(labels.map(label => label.replace(/<[^>]*>/g, ""))).toEqual([t("access.grid.auto"), ""]);
});

test("pay grants explain inactivity outside the narrow table cell until payroll is ready", () => {
  const domains: AccessCatalogDomain[] = ["pay", "sensitive"].map((domain) => ({
    domain, grantable: true, levels: ["view", "edit"],
    operations: [{ operation: `${domain}::view`, level: "view" }, { operation: `${domain}::edit`, level: "edit" }],
  }));
  const inactive = "급여가 활성화되지 않아 급여·민감 급여 그룹 권한은 급여 화면에서 사용할 수 없습니다.";
  for (const payrollReady of [undefined, false, true]) {
    const html = renderToStaticMarkup(<PermissionGrid domains={domains} value={{}} routed={undefined} payrollReady={payrollReady} onChange={() => {}} />);
    const help = html.split("</table>")[0]!.match(/<small[^>]*>.*?<\/small>/g) ?? [];
    expect(help.some((slot) => slot.includes(inactive))).toBe(false);
    expect(html.includes(inactive)).toBe(!payrollReady);
    if (!payrollReady) expect(html.indexOf(inactive)).toBeGreaterThan(html.indexOf("</table>"));
    expect(html).toContain("민감 급여 그룹");
    expect(html).toContain(t("accessCodes.domain.sensitive.help"));
    expect(html).not.toMatch(/건강·민감|건강·장애|노조/);
    expect(html.match(/type="checkbox"/g)).toHaveLength(4);
    expect(html).not.toContain("aria-pressed");
  }
});

test("a role that enters appointments says that it also needs the records, until it reads them", () => {
  const domains = ["hr_basic", "appointment", "exit"].map((domain) => ({ domain, grantable: true, levels: ["view", "edit"], operations: [{ operation: `${domain}::edit`, level: "edit" }] })) as AccessCatalogDomain[];
  const grid = (value: Chosen) => renderToStaticMarkup(<PermissionGrid domains={domains} value={value} routed={undefined} onChange={() => {}} />);
  const needs = t("accessGrants.appointment");
  expect(grid({ appointment: ["edit"] })).toContain(needs);
  expect(grid({ appointment: ["edit"], hr_basic: ["view"] })).not.toContain(needs);
  expect(grid({ appointment: ["view"] })).not.toContain(needs);
  expect(grid({ exit: ["edit"] })).toContain(t("accessGrants.exit.amounts.above"));
  expect(grid({})).not.toContain(t("accessGrants.exit.view"));
  expect(grid({ hr_basic: ["edit"] })).toContain(recordsOpen());
  expect(grid({ hr_basic: ["view"] })).not.toContain(recordsOpen());
});

test("support approval is a server-catalogued authority with approval wording", () => {
  const html = renderToStaticMarkup(<PermissionGrid domains={[
    { domain: "vendor_support", grantable: true, levels: ["approve"], operations: [{ operation: "support_access::approve", level: "approve" }] },
    { domain: "hr_basic", grantable: true, levels: ["approve"], operations: [{ operation: "hr_basic::approve", level: "approve" }] },
  ]} value={{}} routed={undefined} onChange={() => {}} />);
  expect(html).toContain('aria-label="vendor_support 승인"');
  expect(html).toContain('aria-label="인사기본 결정"');
  expect(html.match(/type="checkbox"/g)).toHaveLength(2);
});

test("grouped matrix hides integrity by default and renders category sections, fallback domains, search and granted-only switch", () => {
  const make = (domain: string): AccessCatalogDomain => ({
    domain,
    grantable: true,
    levels: ["view", "edit"],
    operations: [{ operation: `${domain}::view`, level: "view" }],
  });
  const html = renderToStaticMarkup(
    <PermissionGrid
      domains={[make("hr_basic"), make("attendance"), make("leave"), make("pay"), make("audit"), make("integrity"), make("order_read"), make("equipment_register"), make("custom_future")]}
      value={{ audit: ["view"] }}
      routed={undefined}
      onChange={() => {}}
    />,
  );
  expect(html).toContain('type="search"');
  expect(html).toContain('role="switch"');
  expect(html).toContain(t("accessGrants.grid.grantedOnly", { count: 1 }));
  for (const group of ["org_hr", "attendance_leave", "payroll_finance", "governance", "other"] as const) {
    expect(html).toContain(t(`accessGrants.grid.group.${group}`));
  }
  expect(html).toContain(t("accessCodes.domain.audit"));
  expect(html).not.toContain(t("accessCodes.domain.integrity"));
  expect(html).toContain("custom_future");
  expect(html.match(/type="checkbox"/g)).toHaveLength(8);
  expect(html).not.toContain("aria-pressed");
});

test("nothing promises leave while leave cannot be granted", () => {
  const domains = [{ domain: "attendance", grantable: true, levels: ["view" as const, "approve" as const], operations: [{ operation: "attendance::approve", level: "approve" as const }] }];
  const html = renderToStaticMarkup(<PermissionGrid domains={domains} value={{ attendance: ["approve"] }} routed={undefined} onChange={() => {}} />);
  expect(html).toContain(`<strong>${t("accessCodes.domain.attendance")}</strong>`);
  expect(html).not.toContain(t("accessGrants.grid.group.attendance_leave"));
  for (const word of [t("accessCodes.domain.attendance"), t("accessCodes.domain.attendance.help")]) expect(word).not.toContain(t("attendance.tab.leave"));
});

test("grouped matrix exposes integrity domain once integrity-findings toggle is released", async () => {
  vi.resetModules();
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ enabled: ["integrity-findings"] })));
  vi.doMock("react", async (original) => ({
    ...(await original<typeof import("react")>()),
    useSyncExternalStore: (_subscribe: unknown, snapshot: () => unknown) => snapshot(),
  }));
  const i18nMod = await import("@console/i18n");
  await i18nMod.loadCatalog("ko");
  const toggles = await import("../../../lib/release-toggles");
  await toggles.releaseTogglesRead;
  const { PermissionGrid: Grid } = await import("./permission-grid");
  const html = renderToStaticMarkup(
    createElement(Grid, {
      domains: [
        { domain: "audit", grantable: true, levels: ["view"], operations: [{ operation: "audit::view", level: "view" }] },
        { domain: "integrity", grantable: true, levels: ["view", "approve"], operations: [{ operation: "integrity::view", level: "view" }] },
      ],
      value: { integrity: ["view"] },
      routed: undefined,
      onChange: () => {},
    }),
  );
  expect(html).toContain(i18nMod.t("accessCodes.domain.integrity"));
  vi.doUnmock("react");
  vi.unstubAllGlobals();
});

test("group toggle buttons are disabled while filtering and never silently collapse groups after clearing search", async () => {
  vi.resetModules();
  const stateValues: unknown[] = [];
  let cursor = 0;
  vi.doMock("react", async (original) => {
    const actual = await original<typeof import("react")>();
    return {
      ...actual,
      useSyncExternalStore: (_sub: unknown, snapshot: () => unknown) => snapshot(),
      useState: <T,>(initial: T | (() => T)) => {
        const idx = cursor++;
        if (!(idx in stateValues)) {
          stateValues[idx] = typeof initial === "function" ? (initial as () => T)() : initial;
        }
        const setState = (next: T | ((prev: T) => T)) => {
          stateValues[idx] = typeof next === "function" ? (next as (prev: T) => T)(stateValues[idx] as T) : next;
        };
        return [stateValues[idx] as T, setState] as const;
      },
    };
  });
  const i18nMod = await import("@console/i18n");
  await i18nMod.loadCatalog("ko");
  const { PermissionGrid: Grid } = await import("./permission-grid");
  const domains: AccessCatalogDomain[] = [
    { domain: "hr_basic", grantable: true, levels: ["view"], operations: [{ operation: "hr_basic::view", level: "view" }] },
    { domain: "pay", grantable: true, levels: ["view"], operations: [{ operation: "pay::view", level: "view" }] },
  ];
  const findElements = (node: unknown, predicate: (el: ReactElement<Record<string, unknown>>) => boolean): ReactElement<Record<string, unknown>>[] => {
    if (!node || typeof node !== "object") return [];
    if (Array.isArray(node)) return node.flatMap((n) => findElements(n, predicate));
    const rec = node as Record<string, unknown>;
    if ("props" in rec && rec.props && typeof rec.props === "object") {
      const el = node as ReactElement<Record<string, unknown>>;
      const found = predicate(el) ? [el] : [];
      return [
        ...found,
        ...findElements(el.props.children, predicate),
        ...findElements(el.props.groups, predicate),
      ];
    }
    return "header" in rec ? findElements(rec.header, predicate) : [];
  };
  const renderOnce = () => {
    cursor = 0;
    return Grid({ domains, value: { pay: ["view"] }, routed: undefined, onChange: () => {} });
  };

  // Start unfiltered: group toggle buttons are enabled and expanded.
  const initialTree = renderOnce();
  const searchField = findElements(initialTree, (el) => typeof el.props.onChange === "function" && "value" in el.props)[0]!;
  const initialGroupBtns = findElements(initialTree, (el) => "aria-expanded" in el.props);
  expect(initialGroupBtns.length).toBe(2);
  expect(initialGroupBtns.every((b) => !b.props.disabled && b.props["aria-expanded"] === true)).toBe(true);

  // Apply search filter for the payroll domain: group toggle button must be disabled, expanded, and clicking it must not collapse.
  (searchField.props.onChange as (v: string) => void)(i18nMod.t("accessCodes.domain.pay"));
  const filteredTree = renderOnce();
  const filteredGroupBtns = findElements(filteredTree, (el) => "aria-expanded" in el.props);
  expect(filteredGroupBtns.length).toBe(1);
  expect(filteredGroupBtns[0]!.props.disabled).toBe(true);
  expect(filteredGroupBtns[0]!.props["aria-expanded"]).toBe(true);
  (filteredGroupBtns[0]!.props.onClick as () => void)();

  // Clear search filter: group remains expanded (never collapsed behind the scenes) and buttons are re-enabled.
  const filteredSearch = findElements(filteredTree, (el) => typeof el.props.onChange === "function" && "value" in el.props)[0]!;
  (filteredSearch.props.onChange as (v: string) => void)("");
  const clearedTree = renderOnce();
  const clearedGroupBtns = findElements(clearedTree, (el) => "aria-expanded" in el.props);
  expect(clearedGroupBtns.length).toBe(2);
  expect(clearedGroupBtns.every((b) => !b.props.disabled && b.props["aria-expanded"] === true)).toBe(true);
  // Suppress unused import warning on createElement check.
  expect(createElement).toBeTypeOf("function");
  vi.doUnmock("react");
});
