// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps, ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { TagGroup } from "./tag-group";

const hooks = vi.hoisted(() => ({ values: [] as unknown[], cursor: 0 }));
vi.mock("react", async (original) => ({
  ...await original<typeof import("react")>(),
  useId: () => "tag-group-1",
  useState: (initial: unknown) => {
    const index = hooks.cursor++;
    if (!(index in hooks.values)) hooks.values[index] = typeof initial === "function" ? (initial as () => unknown)() : initial;
    return [
      hooks.values[index],
      (next: unknown) => {
        hooks.values[index] = typeof next === "function" ? (next as (prev: unknown) => unknown)(hooks.values[index]) : next;
      },
    ];
  },
  useRef: (initial: unknown) => {
    const index = hooks.cursor++;
    if (!(index in hooks.values)) hooks.values[index] = { current: initial };
    return hooks.values[index];
  },
}));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => { hooks.values = []; });

test("renders a labelled list of removable tags with roving tabindex and localized remove labels", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <TagGroup
      label="Filters"
      items={[
        { id: "a", label: "Seoul", tone: "outline" },
        { id: "b", label: "Busan", tone: "accent" },
      ]}
      onRemove={() => undefined}
    />,
  );
  expect(html).toContain("<ul");
  expect(html).toContain('aria-labelledby="tag-group-1"');
  expect(html).toContain(`aria-label="${t("uiSheet.close")}: Seoul"`);
  expect(html).toContain(`aria-label="${t("uiSheet.close")}: Busan"`);
  expect(html).toContain('tabindex="0"');
  expect(html).toContain('tabindex="-1"');
});

test("renders toggleable tags with aria-pressed and selected styling", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <TagGroup
      aria-label="Statuses"
      items={[
        { id: "active", label: "Active" },
        { id: "paused", label: "Paused", disabled: true },
      ]}
      selectionMode="multiple"
      selectedIds={["active"]}
      onSelectionChange={() => undefined}
    />,
  );
  expect(html).toContain('aria-label="Statuses"');
  expect(html).toContain('aria-pressed="true"');
  expect(html).toContain('data-selected="true"');
  expect(html).toContain('disabled=""');
});

test("supports ArrowRight navigation, Backspace removal, and toggle selection", () => {
  const onRemove = vi.fn();
  const onSelectionChange = vi.fn();
  const renderList = (selectedIds: string[] = []) => {
    hooks.cursor = 0;
    const tree = TagGroup({
      "aria-label": "Tags",
      items: [
        { id: "first", label: "First" },
        { id: "second", label: "Second" },
      ],
      selectionMode: "multiple",
      selectedIds,
      onSelectionChange,
      onRemove,
    });
    const ul = tree.props.children[1] as ReactElement<{ children: ReactElement<{ children: ReactElement<ComponentProps<"button">>[] }>[] }>;
    return ul.props.children;
  };

  const rows = renderList();
  const firstBtn = rows[0]!.props.children[0]!;
  expect(firstBtn.props.tabIndex).toBe(0);

  firstBtn.props.onClick!({} as never);
  expect(onSelectionChange).toHaveBeenCalledWith(["first"]);

  const preventDefault = vi.fn();
  firstBtn.props.onKeyDown!({ key: "ArrowRight", preventDefault } as never);
  expect(preventDefault).toHaveBeenCalledTimes(1);
  expect(renderList(["first"])[1]!.props.children[0]!.props.tabIndex).toBe(0);

  renderList(["first"])[1]!.props.children[0]!.props.onKeyDown!({ key: "Backspace", preventDefault } as never);
  expect(onRemove).toHaveBeenCalledWith("second");
});

test("renders empty message when no items remain", () => {
  hooks.cursor = 0;
  const html = renderToStaticMarkup(
    <TagGroup aria-label="Empty" items={[]} empty="No filters applied" />,
  );
  expect(html).toContain("No filters applied");
  expect(html).not.toContain("<ul");
});
