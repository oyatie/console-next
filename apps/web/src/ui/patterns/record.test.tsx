// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog } from "@console/i18n";
import { beforeAll, expect, test } from "vitest";
import { assertPatternLifecycle, makeHead, makeTabs, mark, readyRead, renderPatternMarkup } from "./pattern-test-helpers";
import { RecordPattern } from "./record";
import { recordOptionalRegions } from "./record-contract";

beforeAll(() => loadCatalog("ko"));

test("RecordPattern satisfies placement, refusal, loading, and failure contracts", async () => {
  await assertPatternLifecycle({
    pattern: "record",
    optionalRegions: recordOptionalRegions,
    render: (q = readyRead) => (
      <RecordPattern
        q={q}
        head={makeHead("record-contract-title")}
        tabs={makeTabs()}
        secNav={mark("secNav")}
        notes={mark("notes")}
        strip={mark("strip")}
        sections={mark("sections")}
        spine={mark("spine")}
        foot={mark("foot")}
        facts={mark("facts")}
        overlays={mark("overlays")}
      />
    ),
    placed: ["head", "asOf", "tabs", "secNav", "notes", "strip", "sections", "spine", "foot", "overlays"],
    stripped: ["asOf", "secNav", "notes", "strip", "sections", "spine", "foot", "facts", "overlays"],
    withheld: ["secNav", "strip", "sections", "spine"],
  });

  const minimal = await renderPatternMarkup(
    <RecordPattern q={readyRead} head={{ title: mark("head") }} sections={mark("sections")} />,
  );
  expect(minimal).toContain('data-contract-region="sections"');
  expect(minimal).not.toContain('data-has-spine');
});

test("a placeholder read keeps the head's read controls and withholds the record's identity and commands", async () => {
  const head = {
    ...makeHead("record-placeholder-title", { filters: mark("filters"), tools: mark("tools") }),
    title: "Public title",
    recordTitle: "Private record",
    crumbs: mark("crumbs"),
    meta: mark("meta"),
    tabs: mark("headTabs"),
  };
  // The record's crumbs and facts keep their room, unseen and unreachable, so the kept controls do not move.
  const unseen = (name: string) => new RegExp(`<span[^>]* inert=""[^>]* aria-hidden="true"[^>]*><bdi data-contract-region="${name}"`);
  const html = await renderPatternMarkup(<RecordPattern q={{ ...readyRead, isPlaceholderData: true }} head={head} sections={mark("sections")} />);
  for (const name of ["asOf", "filters", "headTabs"]) {
    expect(html, name).toContain(`data-contract-region="${name}"`);
    expect(html, name).not.toMatch(unseen(name));
  }
  for (const name of ["crumbs", "meta"]) expect(html, name).toMatch(unseen(name));
  expect(html).not.toContain('data-contract-region="tools"');
  for (const label of ["Private record", "New item", "Action link", "Columns"]) expect(html, label).not.toContain(label);
  expect(html).toContain("Public title");
  const answered = await renderPatternMarkup(<RecordPattern q={readyRead} head={head} sections={mark("sections")} />);
  for (const name of ["asOf", "filters", "headTabs", "crumbs", "meta", "tools"]) {
    expect(answered, name).toContain(`data-contract-region="${name}"`);
    expect(answered, name).not.toMatch(unseen(name));
  }
  expect(answered).toContain("Private record");
});
