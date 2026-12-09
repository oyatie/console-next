// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps, ReactElement } from "react";
import { beforeEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Button } from "../button/button";
import { Tooltip } from "./tooltip";

const tip = vi.hoisted(() => ({ phase: undefined as unknown }));
vi.mock("react", async (orig) => ({
  ...await orig<typeof import("react")>(),
  useId: () => "tip-1",
  useEffect: () => undefined,
  useState: (init: unknown) => {
    if (tip.phase === undefined) tip.phase = typeof init === "function" ? (init as () => unknown)() : init;
    return [tip.phase, (v: unknown) => { tip.phase = typeof v === "function" ? (v as (p: unknown) => unknown)(tip.phase) : v; }];
  },
}));

beforeEach(() => { tip.phase = undefined; });

test("wires aria-describedby on the trigger to a role=tooltip bubble and stays hidden until opened", () => {
  const label = "Details";
  const html = renderToStaticMarkup(
    <Tooltip content="Shows record details">
      <Button>{label}</Button>
    </Tooltip>,
  );
  expect(html).toContain('aria-describedby="tip-1"');
  expect(html).toContain('id="tip-1"');
  expect(html).toContain('role="tooltip"');
  expect(html).toContain('hidden=""');
  expect(html).toContain("Shows record details");
});

test("preserves an existing aria-describedby on the trigger", () => {
  const label = "Action";
  const html = renderToStaticMarkup(
    <Tooltip content="Tooltip copy" defaultOpen placement="bottom">
      <Button aria-describedby="existing-hint">{label}</Button>
    </Tooltip>,
  );
  expect(html).toContain('aria-describedby="existing-hint tip-1"');
  expect(html).toContain('data-placement="bottom"');
  expect(html).toContain('data-open="true"');
  expect(html).not.toContain('hidden=""');
});

test("omits tooltip wiring when disabled", () => {
  const label = "Muted";
  const html = renderToStaticMarkup(
    <Tooltip content="Hidden copy" disabled>
      <Button>{label}</Button>
    </Tooltip>,
  );
  expect(html).not.toContain('role="tooltip"');
  expect(html).not.toContain("aria-describedby");
});

test("opens immediately on focus and dismisses on Escape or blur", () => {
  const label = "Help";
  const render = () => Tooltip({ content: "Keyboard hint", children: <Button>{label}</Button> });
  let tree = render();
  const trigger = tree.props.children[0] as ReactElement<ComponentProps<"button">>;
  expect(tree.props.children[1].props.hidden).toBe(true);

  trigger.props.onFocus!({} as never);
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(false);

  (tree.props.children[0] as ReactElement<ComponentProps<"button">>).props.onKeyDown!({ key: "Escape" } as never);
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(true);

  (tree.props.children[0] as ReactElement<ComponentProps<"button">>).props.onFocus!({} as never);
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(false);

  (tree.props.children[0] as ReactElement<ComponentProps<"button">>).props.onBlur!({} as never);
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(true);
});
