import { afterEach, expect, test, vi } from "vitest";
import { useEffect } from "react";
import { announce, bindAnnouncer, focusSoon, useRoutePresentation } from "./announce";

vi.mock("react", async (original) => ({ ...await original<typeof import("react")>(), useEffect: vi.fn() }));

// A page with a heading, an optional open dialog, and a frame clock; `focused` records who has focus.
function page(tagName = "H2") {
  let queue: FrameRequestCallback[] = [];
  let changed: (() => void) | undefined;
  let observed: MutationObserverInit | undefined;
  const state = { held: false, modalInert: false, focused: "", scrolled: false, dialog: false, inMain: false, keyboard: false, sourceManaged: false, targetManaged: undefined as boolean | undefined, managedCalls: 0 };
  const input = new EventTarget();
  const heading = {
    id: "history", tagName, textContent: "People",
    closest: (selector: string) => state.held || state.modalInert && selector.includes("[inert]") ? {} : null,
    focus: (options?: FocusOptions) => { state.focused = "heading"; state.scrolled = !options?.preventScroll; },
    toggleAttribute: (_: string, force: boolean) => { state.managedCalls++; state.targetManaged = force; },
  };
  vi.stubGlobal("document", {
    documentElement: { dataset: {} },
    addEventListener: input.addEventListener.bind(input),
    // Node's EventTarget requires the options object to remove capture listeners like a browser.
    removeEventListener: (type: string, listener: EventListener, capture = false) => input.removeEventListener(type, listener, { capture }),
    getElementById: (id: string) => (id === "history" ? heading : null),
    querySelectorAll: (selector: string) => selector.includes("h1") ? [heading] : (selector.includes('[role="dialog"]') && state.dialog ? [{ contains: () => false }] : []),
    querySelector: (selector: string) => selector.includes("h1") ? heading : null,
    activeElement: {
      closest: (selector: string) => selector === "main" && state.inMain ? {} : null,
      matches: (selector: string) => selector === ":focus-visible" && state.keyboard,
      hasAttribute: (name: string) => name === "data-focus-managed" && state.sourceManaged,
    },
  });
  vi.stubGlobal("MutationObserver", class {
    constructor(callback: () => void) { changed = callback; }
    observe(_: unknown, options: MutationObserverInit) { observed = options; }
    disconnect() { changed = undefined; }
  });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => queue.push(cb));
  const frame = () => {
    const run = queue;
    queue = [];
    run.forEach((cb) => cb(0));
  };
  return { state, frame, input, later: (cb: FrameRequestCallback) => queue.push(cb),
    mutate: (attribute: string) => { if (observed?.attributeFilter?.includes(attribute)) changed?.(); } };
}
afterEach(() => { vi.unstubAllGlobals(); vi.clearAllMocks(); });

function present(pathname: string) {
  useRoutePresentation(pathname, true);
  return vi.mocked(useEffect).mock.calls.at(-1)![0]();
}

for (const restoreFrame of [0, 1, 2]) {
  test(`route heading yields to focus restored inside main after ${restoreFrame} frames`, () => {
    const { state, frame } = page();
    const cleanup = present(`/restored-${restoreFrame}`);
    for (let i = 0; i < restoreFrame; i++) frame();
    state.focused = "row";
    state.inMain = true;
    for (let i = restoreFrame; i < 4; i++) frame();
    expect(state.focused).toBe("row");
    cleanup?.();
  });
}

test.each(["body", "nav link"])("route heading takes focus when it was left on %s outside main", (focused) => {
  const { state, frame } = page();
  state.focused = focused;
  const cleanup = present(`/outside-${focused}`);
  frame();
  frame();
  frame();
  expect(state.focused).toBe("heading");
  cleanup?.();
});

test("route heading checks current focus again even when main held it at scheduling", () => {
  const { state, frame } = page();
  state.inMain = true;
  const cleanup = present("/focus-left-main");
  frame();
  state.inMain = false;
  state.focused = "nav link";
  frame();
  frame();
  expect(state.focused).toBe("heading");
  cleanup?.();
});

test("an explicit command landmark still takes focus from another element inside main", () => {
  const { state, frame } = page();
  state.focused = "trigger";
  state.inMain = true;
  focusSoon("history");
  frame();
  frame();
  expect(state.focused).toBe("heading");
});

test("a managed heading does not pass a keyboard ring to the next managed heading", () => {
  const { state, frame } = page();
  state.keyboard = true;
  state.sourceManaged = true;
  focusSoon("history");
  frame();
  frame();
  expect(state.targetManaged).toBe(true);
});

test.each(["H1", "H2", "H6"])("heading %s marks managed focus only when keyboard focus was not visible", (tag) => {
  const { state, frame } = page(tag);
  state.keyboard = true;
  focusSoon("history");
  frame();
  frame();
  expect(state.managedCalls).toBe(1);
  expect(state.targetManaged).toBe(false);
});

test.each(["DIV", "H0", "H7", "AUTH2", "H10"])("non-heading %s takes focus without toggling managed heading state", (tag) => {
  const { state, frame } = page(tag);
  focusSoon("history");
  frame();
  frame();
  expect(state.focused).toBe("heading");
  expect(state.managedCalls).toBe(0);
});

test("with no dialog the landmark gets focus on the second frame", () => {
  const { state, frame } = page();
  focusSoon("gone", "history");
  frame();
  expect(state.focused).toBe("");
  frame();
  expect(state.focused).toBe("heading");
  // A command's landmark is brought into view with its focus.
  expect(state.scrolled).toBe(true);
});

test("a dialog that unmounts late does not win: its focus restore runs first, the landmark last", () => {
  const { state, frame, later } = page();
  state.dialog = true;
  focusSoon("history");
  frame();
  frame();
  frame();
  expect(state.focused).toBe("");
  // The dialog unmounts between frames; React Aria queues its restore to the trigger for the next frame.
  state.dialog = false;
  later(() => (state.focused = "trigger"));
  frame();
  frame();
  expect(state.focused).toBe("heading");
});

test("an explicit return owns the dialog restore before a virtualized table can queue another focus move", () => {
  const { state, frame, input, later } = page();
  state.dialog = true;
  focusSoon("history");
  frame();
  state.dialog = false;
  const restore = new Event("react-aria-focus-scope-restore", { cancelable: true, bubbles: true });
  const stopPropagation = vi.spyOn(restore, "stopPropagation");
  input.dispatchEvent(restore);
  // React Aria's table intercepts this event and schedules a collection focus effect after the return.
  if (!stopPropagation.mock.calls.length) later(() => later(() => { state.focused = "other-row"; }));
  frame();
  frame();
  expect(restore.defaultPrevented).toBe(true);
  expect(state.focused).toBe("heading");
  expect(stopPropagation).toHaveBeenCalledOnce();
  const next = new Event("react-aria-focus-scope-restore", { cancelable: true });
  input.dispatchEvent(next);
  expect(next.defaultPrevented).toBe(false);
});

test("route presentation leaves React Aria in charge of its dialog restore", () => {
  const { frame, input } = page();
  const cleanup = present("/dialog-owns-return");
  frame();
  const restore = new Event("react-aria-focus-scope-restore", { cancelable: true });
  input.dispatchEvent(restore);
  expect(restore.defaultPrevented).toBe(false);
  cleanup?.();
});

test("a dialog that stays open keeps focus inside it: the call gives up", () => {
  const { state, frame, input } = page();
  state.dialog = true;
  focusSoon("history");
  for (let i = 0; i < 100; i++) frame();
  expect(state.focused).toBe("");
  const restore = new Event("react-aria-focus-scope-restore", { cancelable: true });
  input.dispatchEvent(restore);
  expect(restore.defaultPrevented).toBe(false);
});

test("a target still rendering is waited for (a tab a navigation opens), not given up after two quiet frames", () => {
  let queue: FrameRequestCallback[] = [];
  let rendered = false;
  const state = { focused: "" };
  vi.stubGlobal("document", {
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    getElementById: (id: string) => (rendered && id === "ev-1" ? { closest: () => null, focus: () => (state.focused = "row") } : null),
    querySelectorAll: () => [],
  });
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => queue.push(cb));
  const frame = () => {
    const run = queue;
    queue = [];
    run.forEach((cb) => cb(0));
  };
  focusSoon("ev-1", "history");
  for (let i = 0; i < 5; i++) frame();
  expect(state.focused).toBe("");
  rendered = true;
  frame();
  expect(state.focused).toBe("row");
});

for (const type of ["pointerdown", "keydown"]) {
  test(`a delayed dialog focus restore yields to the user's next ${type}`, () => {
    const { state, frame, input } = page();
    state.dialog = true;
    focusSoon("history");
    frame();
    state.dialog = false;
    frame();
    input.dispatchEvent(new Event(type));
    const restore = new Event("react-aria-focus-scope-restore", { cancelable: true });
    input.dispatchEvent(restore);
    expect(restore.defaultPrevented).toBe(false);
    state.focused = "chosen-box";
    frame();
    expect(state.focused).toBe("chosen-box");
  });
}

test("a held route heading waits for reveal before taking focus", () => {
  const { state, frame, mutate } = page();
  state.held = true;
  const cleanup = present("/held-heading");
  frame(); frame(); frame();
  expect(state.focused).toBe("");
  state.held = false;
  mutate("data-phase-pending");
  frame(); frame(); frame();
  expect(state.focused).toBe("heading");
  // Frames after the reveal, the reader may have scrolled: the heading takes focus where it is.
  expect(state.scrolled).toBe(false);
  cleanup?.();
});

test("a modal-inert route announces its title before the save receipt", () => {
  const { state, frame, mutate } = page();
  state.modalInert = true;
  state.dialog = true;
  const messages = vi.fn();
  const unbind = bindAnnouncer(messages);
  const cleanup = present("/modal-inert-heading");
  try {
    frame();
    expect(messages).toHaveBeenCalledOnce();
    expect(messages.mock.calls[0]![0]).toContain("People");
    expect(state.focused).toBe("");
    announce("Saved");
    state.modalInert = false;
    mutate("inert");
    frame();
    expect(messages).toHaveBeenLastCalledWith("Saved");
  } finally { cleanup?.(); unbind(); }
});
