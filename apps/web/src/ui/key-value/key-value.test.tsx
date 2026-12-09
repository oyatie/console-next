// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup as html } from "react-dom/server";
import { loadCatalog } from "@console/i18n";
import { KeyValue, StatRow, type StatRowItem } from "./key-value";

beforeAll(() => loadCatalog("ko"));

test("KeyValue renders facts and actions", () => {
  const fix = "Fix";
  const out = html(
    <KeyValue
      items={[
        { key: "1", label: "Representative", value: "Hong Gil-dong", action: <button>{fix}</button> },
        { key: "2", label: "Status", value: "Active", readOnly: true },
      ]}
      label="Facts"
    />
  );
  expect(out).toContain("Representative");
  expect(out).toContain("Hong Gil-dong");
  expect(out).toContain("Fix");
  expect(out).not.toContain("aria-readonly");
  expect(out).not.toContain('tabindex="0"');
});

test("KeyValue renders loading state with skeleton and aria-busy", () => {
  const out = html(<KeyValue items={[]} loading />);
  expect(out).toContain('aria-busy="true"');
  expect(out).toContain('role="status"');
});

test("KeyValue renders empty state keeps its labelled container without domain prose", () => {
  const out = html(<KeyValue items={[]} />);
  expect(out).not.toContain("조직도");
  expect(out).toContain('<dl');
});

test("KeyValue renders error state with role alert and data-state error", () => {
  const out = html(<KeyValue items={[]} error="Failed to load facts" />);
  expect(out).toContain('role="alert"');
  expect(out).toContain('data-state="error"');
  expect(out).toContain("Failed to load facts");
});

test("StatRow renders KPI numbers and labels", () => {
  const items: readonly StatRowItem[] = [
    { key: "total", label: "Total Headcount", value: "128", meta: "Active" },
    { key: "active", label: "Active", value: "120", tone: "warn", active: true },
  ];
  const out = html(
    <StatRow items={items} label="Summary" />
  );
  expect(out).toContain("Total Headcount");
  expect(out).toContain("128");
  expect(out).toContain("Active");
  expect(out).toContain('data-tone="warn"');
  expect(out).toContain('data-active="true"');
});


test("read-only facts omit write actions without unsupported ARIA attributes", () => {
  const action = "Edit";
  const out = html(<KeyValue readOnly items={[{ key: "name", label: "Name", value: "Company", action: <button>{action}</button> }]} />);
  expect(out).toContain("Company");
  expect(out).not.toContain("<button");
  expect(out).not.toContain("aria-readonly");
});

test("KeyValue dense mode with actions sets both data-density and data-acts for the 3-column grid", () => {
  const fix = "Fix";
  const out = html(
    <KeyValue
      density="dense"
      items={[
        { key: "name", label: "Representative", value: "Hong Gil-dong", action: <button type="button">{fix}</button> },
        { key: "status", label: "Status", value: "Active" },
      ]}
    />,
  );
  expect(out).toContain('data-density="dense"');
  expect(out).toContain('data-acts="true"');
  expect(out).toContain("Fix");
});

test("StatRow renders href and to link variants with aria-current and optional router renderLink", () => {
  const out = html(
    <StatRow
      label="Summary"
      renderLink={(item, props) => (
        <a data-router-link={item.to} href={props.href} className={props.className} aria-current={props["aria-current"]}>
          {props.children}
        </a>
      )}
      items={[
        { key: "people", label: "People", value: "128", to: "/people", active: true },
        { key: "report", label: "Report", value: "4", href: "#report" },
        { key: "filter", label: "Filter", value: "3", onPress: () => {}, active: false },
      ]}
    />,
  );
  expect(out).toContain('data-router-link="/people"');
  expect(out).toContain('href="/people"');
  expect(out).toContain('aria-current="page"');
  expect(out).toContain('href="#report"');
  expect(out).toContain('data-interactive="true"');
  expect(out).toContain('aria-pressed="false"');
  // Links use aria-current rather than aria-pressed.
  const firstLink = out.slice(out.indexOf('data-router-link="/people"'), out.indexOf("</a>"));
  expect(firstLink).not.toContain("aria-pressed");
});

test("StatRow falls back to native anchor when to is given without renderLink", () => {
  const out = html(
    <StatRow
      label="Summary"
      items={[{ key: "approvals", label: "Approvals", value: "7", to: "/approvals" }]}
    />,
  );
  expect(out).toContain('<a href="/approvals"');
  expect(out).toContain('data-interactive="true"');
});
