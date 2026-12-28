// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { NO_SELECTION, type Selection } from "../../../ui/long-table/selection";
import { bulkSelection } from "./use-bulk-selection";

const LEFT = "/people?status=EXITED";
const picked: Selection = { kind: "ids", ids: new Set(["p-1", "p-2"]) };

/** The router as far as the hand-over reads it: where it is, and what it says before it goes on. In Node the real one never moves. */
function routerAt(first: string) {
  const at = (href: string) => {
    const { pathname, searchParams } = new URL(href, "http://list");
    return { href, pathname, search: Object.fromEntries(searchParams) };
  };
  const heard = new Set<(event: { toLocation: ReturnType<typeof at> }) => void>();
  const state = { location: at(first) };
  return {
    state,
    subscribe: (_: string, said: (event: { toLocation: ReturnType<typeof at> }) => void) => (heard.add(said), () => void heard.delete(said)),
    go: (href: string) => {
      const toLocation = at(href);
      for (const said of heard) said({ toLocation });
      state.location = toLocation;
    },
  };
}

/** Two people ticked in the list at LEFT, and the workspace for them open. */
function opened(workspace = "/people?status=EXITED&tab=appointments") {
  const router = routerAt(LEFT);
  bulkSelection.hand(new Map([["p-1", "Kim"], ["p-2", "Lee"]]), picked, router as unknown as Parameters<typeof bulkSelection.hand>[2]);
  router.go(workspace);
  /** What the list opens with where the router is now, `kept` being what it remembers itself. */
  const list = (kept: Selection = NO_SELECTION) => bulkSelection.ticks(router.state.location.href, kept);
  return { go: router.go, list };
}

test.each(["/people?status=EXITED&tab=appointments", "/people/renew?"])("straight back from a workspace (%s) to the list it was opened from, the people are still ticked", (workspace) => {
  const { go, list } = opened(workspace);
  // A step of the workspace itself is no way out of it.
  go(`${workspace}&sel=x`);
  bulkSelection.drop("p-2");
  // Cancel leads to the list as it was left, filter and all.
  expect(bulkSelection.back()).toEqual({ status: "EXITED" });
  go(LEFT);
  expect(list()).toEqual({ kind: "ids", ids: new Set(["p-1"]) });
});

test.each([["another filter", "/people?status=PRE_HIRE"], ["another page", "/home"]])("after %s nobody is ticked, there or back in the list", (_, to) => {
  const { go, list } = opened();
  go(to);
  expect(list()).toEqual(NO_SELECTION);
  go(LEFT);
  expect(list()).toEqual(NO_SELECTION);
  // Nor by the list's own memory of that visit; ticks it was given since are its own.
  expect(list(picked)).toEqual(NO_SELECTION);
  const since: Selection = { kind: "ids", ids: new Set(["p-9"]) };
  expect(list(since)).toBe(since);
  expect(bulkSelection.back()).toEqual({});
});

test("once something is saved for them nobody is ticked, whichever way back is taken", () => {
  const { go, list } = opened();
  bulkSelection.spend();
  go(LEFT);
  expect(list(picked)).toEqual(NO_SELECTION);
  go("/home");
  go(LEFT);
  expect(list(picked)).toEqual(NO_SELECTION);
});

test("people picked elsewhere, for what they are missing, do not become the list's", () => {
  const { go, list } = opened();
  bulkSelection.set(new Map([["p-9", "Park"]]));
  go(LEFT);
  expect(list(picked)).toEqual(NO_SELECTION);
});
