// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps, ReactElement } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Button } from "../button/button";
import { Tooltip } from "./tooltip";

const tip = vi.hoisted(() => ({
  phase: undefined as unknown,
  root: null as { contains: (target: unknown) => boolean } | null,
  effects: [] as (() => void | (() => void))[],
}));
vi.mock("react", async (orig) => ({
  ...await orig<typeof import("react")>(),
  useId: () => "tip-1",
  useRef: () => ({ current: tip.root }),
  useEffect: (fn: () => void | (() => void)) => { tip.effects.push(fn); },
  useState: (init: unknown) => {
    if (tip.phase === undefined) tip.phase = typeof init === "function" ? (init as () => unknown)() : init;
    return [tip.phase, (v: unknown) => { tip.phase = typeof v === "function" ? (v as (p: unknown) => unknown)(tip.phase) : v; }];
  },
}));

beforeEach(() => {
  tip.phase = undefined;
  tip.root = null;
  tip.effects = [];
});
afterEach(() => vi.unstubAllGlobals());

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

test("toggles on touch pointerdown and dismisses on outside pointerdown or non-composing Escape", () => {
  class FakeNode {
    readonly tag = "fake";
  }
  const inside = new FakeNode();
  const outside = new FakeNode();
  const listeners = new Map<string, (event: unknown) => void>();
  vi.stubGlobal("Node", FakeNode);
  vi.stubGlobal("document", {
    addEventListener: (type: string, fn: (event: unknown) => void) => listeners.set(type, fn),
    removeEventListener: (type: string) => listeners.delete(type),
  });
  tip.root = { contains: (target) => target === inside };

  const label = "Info";
  const render = () => {
    tip.effects = [];
    return Tooltip({ content: "Touch hint", children: <Button>{label}</Button> });
  };
  let tree = render();
  const trigger = () => tree.props.children[0] as ReactElement<ComponentProps<"button">>;

  // Mouse pointerdown does not open the tooltip directly.
  trigger().props.onPointerDown!({ pointerType: "mouse" } as never);
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(true);

  // Touch pointerdown toggles open, then closed.
  trigger().props.onPointerDown!({ pointerType: "touch" } as never);
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(false);

  const cleanups = tip.effects.map((fn) => fn()).filter(Boolean) as (() => void)[];
  // Composing Escape and inside pointerdown leave it open.
  listeners.get("keydown")?.({ key: "Escape", isComposing: true });
  listeners.get("pointerdown")?.({ target: inside });
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(false);

  // Outside pointerdown closes it.
  listeners.get("pointerdown")?.({ target: outside });
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(true);

  // Second touch toggles open then closed again.
  trigger().props.onPointerDown!({ pointerType: "touch" } as never);
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(false);
  trigger().props.onPointerDown!({ pointerType: "touch" } as never);
  tree = render();
  expect(tree.props.children[1].props.hidden).toBe(true);

  cleanups.forEach((fn) => fn());
  expect(listeners.size).toBe(0);
});
