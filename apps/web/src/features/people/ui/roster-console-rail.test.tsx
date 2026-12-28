// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { EMPLOYMENT_TYPES } from "../domain/register";
import type { Place } from "../domain/places";
import { RosterConsoleRail } from "./roster-console-rail";

type EmployeeFacets = components["schemas"]["EmployeeFacets"];

beforeAll(() => loadCatalog("ko"));

function renderRail(over: Partial<Parameters<typeof RosterConsoleRail>[0]> = {}) {
  return renderToStaticMarkup(
    <RosterConsoleRail
      places={[]}
      facets={undefined}
      unit={null}
      empTypes={new Set()}
      setEmpTypes={vi.fn()}
      review={[]}
      inProbation={false}
      addressMissing={false}
      registerMissingCount={0}
      addressMissingCount={0}
      probationCount={0}
      soonDays={60}
      contractSoonCount={0}
      activeFilterCount={0}
      q=""
      status="current"
      setFilter={vi.fn()}
      resetAll={vi.fn()}
      {...over}
    />,
  );
}

const checkboxes = (html: string) => html.match(/<input\b[^>]*type="checkbox"/g)?.length ?? 0;

test("the rail exposes all 9 employment types, missing register/address, and probation/contract filters", () => {
  const html = renderRail();
  // 9 employment types + missingAny + addressMissing + probation + contract
  expect(checkboxes(html)).toBe(13);
  for (const code of EMPLOYMENT_TYPES) {
    expect(html).toContain(label(EMPLOYMENT_TYPE, code));
  }
  expect(html).toContain(t("people.rail.addressMissing"));
  expect(html).toContain(t("people.rail.inProbation"));

  // Without contract renewal window setting, contract ending hides while probation stays visible.
  const noWindow = renderRail({ soonDays: undefined });
  expect(checkboxes(noWindow)).toBe(12);
  expect(noWindow).toContain(t("people.rail.inProbation"));
  expect(noWindow).not.toContain(t("people.rail.contractEnding"));
});

test("the rail renders live server facet counts for employment types, missing address, and probation", () => {
  const facets: EmployeeFacets = {
    total: 50,
    status: [],
    employment_type: [
      { value: "REGULAR", count: 31 },
      { value: "INTERN", count: 7 },
      { value: "FREELANCE", count: 2 },
    ],
    legal_entity: [],
    workplace: [],
    review: {
      register_review_required: 5,
      identity_review_required: 0,
      home_branch_review_required: 0,
      lifecycle_apply_failed: 0,
      contract_ended: 0,
      contract_ending_before: 4,
    },
  };
  const html = renderRail({ facets, addressMissingCount: 9, probationCount: 6 });
  expect(html).toContain(">31</data>");
  expect(html).toContain(">7</data>");
  expect(html).toContain(">2</data>");
  expect(html).toContain(">9</data>");
  expect(html).toContain(">6</data>");
});

test("reset button is disabled when no filters or url ids are active, and enabled on /people?ids=...", () => {
  const clearLabel = t("people.rail.clear");
  const idleHtml = renderRail({ activeFilterCount: 0, idsActive: false });
  const idleReset = idleHtml.match(/<button\b[^>]*>[\s\S]*?<\/button>/g)?.find((b) => b.includes(clearLabel));
  expect(idleReset).toBeDefined();
  expect(idleReset).toContain("disabled");

  const idsHtml = renderRail({ activeFilterCount: 1, idsActive: true });
  const idsReset = idsHtml.match(/<button\b[^>]*>[\s\S]*?<\/button>/g)?.find((b) => b.includes(clearLabel));
  expect(idsReset).toBeDefined();
  expect(idsReset).not.toContain("disabled");
});

const place = (id: string, count: number, children: Place[] = []): Place => ({ id, name: `Unit ${id}`, count, children });
const names = (html: string) => [...html.matchAll(/>Unit ([\w:]+)<\/bdi>/g)].map(m => m[1]);

test("the tree opens down to the chosen team, and each place carries its number", () => {
  const places = [place("le:a", 9, [place("wp:1", 9, [place("d", 6, [place("t", 4)])])]), place("le:b", 3, [place("wp:2", 2, [place("x", 2)]), place("wp:3", 1)])];
  expect(names(renderRail({ places }))).toEqual(["le:a", "wp:1", "d", "t", "le:b"]);
  const html = renderRail({ places, unit: "x" });
  expect(names(html)).toEqual(["le:a", "wp:1", "d", "t", "le:b", "wp:2", "x", "wp:3"]);
  expect(html).toContain(">4</data>");
  expect(html.match(/<input\b[^>]*checked=""[^>]*>/g)).toHaveLength(1);
});
