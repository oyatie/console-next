// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { chromium, type Browser, type Page } from "@playwright/test";
import { recordShifts, SHIFT_BUDGET } from "../e2e/stability";

let browser: Browser;
let page: Page;
beforeAll(async () => {
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  // Before the recorder, so a test can act between a shift and the recorder's look at it.
  await page.addInitScript(() => new PerformanceObserver(() => dispatchEvent(new Event("shifted"))).observe({ type: "layout-shift", buffered: true }));
  await page.addInitScript(recordShifts);
  await page.route("https://stability.test/**", route => route.fulfill({
    contentType: "text/html",
    body: '<button id="command">Save</button><div id="content" style="height:500px;background:gray">Record</div>',
  }));
}, 60_000);
afterAll(async () => { await browser?.close(); });

test.each(["auth/token/refresh", "auth/privacy-consent/status", "background/status"])("counts cold-load shifts immediately after POST %s", async path => {
  await page.goto("https://stability.test/");
  await page.evaluate(() => new Promise(requestAnimationFrame));
  await page.evaluate(async path => {
    await fetch(`/api/v1/${path}`, { method: "POST" });
    document.getElementById("content")!.style.marginTop = "200px";
  }, path);
  await expect.poll(() => page.evaluate(() => window.__shifts?.reduce((total, shift) => total + shift.value, 0) ?? 0)).toBeGreaterThan(SHIFT_BUDGET);
});

test("a user command still exempts its own result", async () => {
  await page.goto("https://stability.test/");
  await page.evaluate(() => {
    document.getElementById("command")!.onclick = async () => {
      await fetch("/api/v1/record", { method: "POST" });
      document.getElementById("content")!.style.marginTop = "200px";
    };
  });
  await page.click("#command");
  await page.waitForFunction(() => document.getElementById("content")!.style.marginTop === "200px");
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  expect(await page.evaluate(() => window.__shifts)).toEqual([]);
});

test.each([["sends a command", "POST", false], ["only starts a read", "GET", true]] as const)("a slow drag that %s as it is let go: what moves with the answer is charged: %s", async (_, method, charged) => {
  await page.goto("https://stability.test/");
  await page.evaluate(method => {
    addEventListener("pointerup", async () => {
      await fetch("/api/v1/order", { method });
      await new Promise(resolve => setTimeout(resolve, 600));
      document.getElementById("content")!.style.marginTop = "200px";
    }, { once: true });
  }, method);
  await page.mouse.move(100, 200);
  await page.mouse.down();
  await page.mouse.move(100, 300, { steps: 4 });
  await page.waitForTimeout(700);
  await page.mouse.up();
  await page.waitForFunction(() => document.getElementById("content")!.style.marginTop === "200px");
  await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 400)));
  expect((await page.evaluate(() => window.__shifts!)).length > 0).toBe(charged);
});

test.each(["under the held mouse, let go at once", "just after the mouse comes up"])("what a read that answered during a press moves is charged: %s", async when => {
  await page.goto("https://stability.test/");
  await page.evaluate(held => {
    const move = () => setTimeout(() => { document.getElementById("content")!.style.marginTop = "200px"; }, 250);
    addEventListener("pointerdown", async () => {
      await fetch("/api/v1/status");
      document.title = "answered";
      if (held) move();
    }, { once: true });
    if (held) addEventListener("shifted", () => dispatchEvent(new PointerEvent("pointerup")), { once: true });
    else addEventListener("pointerup", move, { once: true });
  }, when.startsWith("under"));
  await page.mouse.move(100, 200);
  await page.mouse.down();
  try {
    await page.waitForFunction(() => document.title === "answered");
    if (when.startsWith("just")) await page.mouse.up();
    await page.waitForFunction(() => document.getElementById("content")!.style.marginTop === "200px");
    await expect.poll(() => page.evaluate(() => window.__shifts!.length)).toBeGreaterThan(0);
  } finally { await page.mouse.up(); }
});

test.each(["GET", "POST"])("a command waits for its slow %s refresh before the rendering window", async method => {
  await page.goto("https://stability.test/");
  await page.route("**/api/v1/refresh", async route => {
    await new Promise(resolve => setTimeout(resolve, 1200));
    await route.fulfill({ json: {} });
  });
  await page.evaluate(method => {
    document.getElementById("command")!.onclick = async () => {
      await fetch("/api/v1/record", { method: "POST" });
      const refresh = fetch("/api/v1/refresh", { method });
      setTimeout(() => { document.getElementById("content")!.style.marginTop = "100px"; }, 1100);
      await refresh;
      await new Promise(resolve => setTimeout(resolve, 600));
      document.getElementById("content")!.style.marginTop = "200px";
    };
  }, method);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.waitForFunction(() => document.getElementById("content")!.style.marginTop === "200px");
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  expect(await page.evaluate(() => window.__shifts)).toEqual([]);
  await page.unroute("**/api/v1/refresh");
});

test("a command sent in the same tick as its press keeps its exemption", async () => {
  await page.goto("https://stability.test/");
  await page.route("**/api/v1/refresh", async route => {
    await new Promise(resolve => setTimeout(resolve, 1200));
    await route.fulfill({ json: {} });
  });
  await page.getByRole("button", { name: "Save", exact: true }).evaluate(button => {
    (button as HTMLElement).onclick = async () => {
      await fetch("/api/v1/record", { method: "POST" });
      await fetch("/api/v1/refresh");
      document.getElementById("content")!.style.marginTop = "200px";
    };
    // Force the coarsened-clock tie regardless of this browser's timer precision.
    const clock = performance.now;
    const now = clock.call(performance);
    performance.now = () => now;
    try {
      button.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
      (button as HTMLElement).click();
    } finally { performance.now = clock; }
  });
  await page.waitForFunction(() => document.getElementById("content")!.style.marginTop === "200px");
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  expect(await page.evaluate(() => window.__shifts)).toEqual([]);
  await page.unroute("**/api/v1/refresh");
});

test("a read started after the command continuation window still counts", async () => {
  await page.goto("https://stability.test/");
  await page.evaluate(() => {
    document.getElementById("command")!.onclick = async () => {
      await fetch("/api/v1/record", { method: "POST" });
      await new Promise(resolve => setTimeout(resolve, 1100));
      await fetch("/api/v1/background");
      document.getElementById("content")!.style.marginTop = "200px";
    };
  });
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.waitForFunction(() => document.getElementById("content")!.style.marginTop === "200px");
  await expect.poll(() => page.evaluate(() => window.__shifts?.reduce((total, shift) => total + shift.value, 0) ?? 0)).toBeGreaterThan(SHIFT_BUDGET);
});

test("a refresh answer cannot promote a background POST to a command", async () => {
  await page.goto("https://stability.test/");
  await page.route("**/api/v1/refresh", async route => {
    await new Promise(resolve => setTimeout(resolve, 800));
    await route.fulfill({ json: {} });
  });
  await page.route("**/api/v1/background", async route => {
    await new Promise(resolve => setTimeout(resolve, 1200));
    await route.fulfill({ json: {} });
  });
  await page.evaluate(() => {
    document.getElementById("command")!.onclick = async () => {
      await fetch("/api/v1/record", { method: "POST" });
      await fetch("/api/v1/refresh");
      await fetch("/api/v1/background", { method: "POST" });
      document.getElementById("content")!.style.marginTop = "200px";
    };
  });
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.waitForFunction(() => document.getElementById("content")!.style.marginTop === "200px");
  await expect.poll(() => page.evaluate(() => window.__shifts?.reduce((total, shift) => total + shift.value, 0) ?? 0)).toBeGreaterThan(SHIFT_BUDGET);
  await page.unroute("**/api/v1/refresh");
  await page.unroute("**/api/v1/background");
});

// Chromium lists only nodes that still have a box: a removed control is no source, while an empty current rect means
// the control was pushed out of view (a late card landing above a sign-in button: "469,478 342×24 → 0,0 0×0"),
// which loses the press as surely as any move.
test.each([
  ["removed", 0, false, undefined],
  ["pushed out of view", 900, true, /「Continue」 \(.+ → 0,0 0×0\)/],
  ["nudged 8 px", 8, true, undefined],
] as const)("a control %s after an input and a late read", async (_, push, control, source) => {
  await page.goto("https://stability.test/");
  await page.evaluate(() => {
    const content = document.getElementById("content")!;
    content.innerHTML = '<input type="checkbox" aria-label="Agree"><button>Continue</button><p>Recorded</p>';
    content.style.cssText = "display:flex;flex-direction:column;align-items:start;padding-top:400px";
  });
  await page.evaluate(() => new Promise(requestAnimationFrame));
  await page.getByRole("checkbox", { name: "Agree" }).press("Space");
  await page.evaluate(async push => {
    // Past the press's own frame, inside its 500 ms window, after a read landed: as the late card did.
    await new Promise(resolve => setTimeout(resolve, 100));
    await fetch("/api/v1/late");
    const button = document.querySelector("#content button")!;
    const block = document.createElement("div");
    block.style.height = `${push}px`;
    if (push) button.before(block);
    else button.remove();
  }, push);
  // The recorder decides an input-adjacent shift 300 ms after it.
  await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 600)));
  const shifts = await page.evaluate(() => window.__shifts ?? []);
  const nodes = shifts.flatMap(shift => shift.nodes);
  // The line below the button moves in every case, so each records a shift: what it names decides.
  expect(nodes).toContainEqual(expect.stringContaining("「Recorded」"));
  expect(nodes.some(node => node.includes("「Continue」"))).toBe(push > 0);
  expect(shifts.some(shift => shift.control)).toBe(control);
  if (source) expect(nodes).toContainEqual(expect.stringMatching(source));
});

test.each([0, 450])("a read chain spaced %i ms apart cannot hide a control moving 4 s after the write", async spacing => {
  await page.goto("https://stability.test/");
  await page.route("**/api/v1/chain/*", async route => {
    await new Promise(resolve => setTimeout(resolve, 300));
    await route.fulfill({ json: {} });
  });
  await page.evaluate(spacing => {
    const content = document.getElementById("content")!;
    const button = document.createElement("button");
    button.textContent = "Continue";
    content.append(button);
    document.getElementById("command")!.onclick = async () => {
      await fetch("/api/v1/record", { method: "POST" });
      setTimeout(() => { content.style.marginTop = "150px"; }, 4000);
      for (let i = 0; i < 20; i++) {
        await fetch(`/api/v1/chain/${i}`);
        await new Promise(resolve => setTimeout(resolve, spacing));
      }
      content.dataset.chainComplete = "true";
    };
  }, spacing);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.waitForFunction(() => document.getElementById("content")!.dataset.chainComplete === "true");
  await expect.poll(() => page.evaluate(() => window.__shifts?.some(shift => shift.control) ?? false)).toBe(true);
  await page.unroute("**/api/v1/chain/*");
}, 60_000);

/** A typed field over a block that carries a control: a line drawn between them moves the control. */
async function fieldOverControl() {
  await page.goto("https://stability.test/");
  await page.evaluate(() => {
    document.getElementById("content")!.innerHTML = '<input aria-label="Day"><div id="line"></div><fieldset><button>Continue</button></fieldset>';
  });
  await page.evaluate(() => new Promise(requestAnimationFrame));
  return page.getByRole("textbox", { name: "Day" });
}
const settle = () => page.evaluate(() => new Promise(resolve => setTimeout(resolve, 600)));

// Playwright's blur() sends no key or pointer: the commit it draws (a refused date's error) was charged as a load
// to the typing before it once a read had landed in between.
test("what leaving a typed field draws is its own result after a read landed since the typing", async () => {
  const day = await fieldOverControl();
  await day.evaluate(input => { (input as HTMLInputElement).onblur = () => { document.getElementById("line")!.textContent = "Month 13 is not a month."; }; });
  await day.fill("2026-13-01");
  await page.evaluate(async () => {
    await fetch("/api/v1/preview");
    await new Promise(resolve => setTimeout(resolve, 100));
  });
  await day.blur();
  await settle();
  expect(await page.evaluate(() => window.__shifts)).toEqual([]);
});

test.each(["left", "disabled", "removed", "hidden", "inert", "left for a control"] as const)("a read landing after typing still moves a control when the field is %s", async how => {
  const day = await fieldOverControl();
  await day.fill("2026-10-26");
  if (how === "left") await day.blur();
  await page.evaluate(async how => {
    await new Promise(resolve => setTimeout(resolve, 100));
    await fetch("/api/v1/late");
    const field = document.querySelector<HTMLInputElement>("#content input")!;
    // Chromium blurs the field each way: here that is the read's render, not the user leaving it.
    if (how === "disabled") field.disabled = true;
    if (how === "removed") field.remove();
    if (how === "hidden") field.hidden = true;
    if (how === "inert") field.inert = true;
    if (how === "left for a control") document.querySelector<HTMLElement>("#content button")!.focus();
    document.getElementById("line")!.style.height = "60px";
  }, how);
  await settle();
  expect((await page.evaluate(() => window.__shifts ?? [])).some(shift => shift.control)).toBe(true);
});

test("a command sent from a typed field keeps its exemption when the page then leaves the field", async () => {
  const day = await fieldOverControl();
  await day.evaluate(input => {
    (input as HTMLInputElement).onkeydown = async e => {
      if (e.key !== "Enter") return;
      const sent = fetch("/api/v1/record", { method: "POST" });
      (input as HTMLInputElement).blur();
      await sent;
      await new Promise(resolve => setTimeout(resolve, 100));
      document.getElementById("content")!.style.marginTop = "200px";
    };
  });
  await day.fill("Synthetic");
  await day.press("Enter");
  await page.waitForFunction(() => document.getElementById("content")!.style.marginTop === "200px");
  await settle();
  expect(await page.evaluate(() => window.__shifts)).toEqual([]);
});

// A slow machine paints what the typing drew later than a fixed time (74 ms on CI), a read landed in between: that
// first frame is still the typing's own. The frame after it is not.
test.each([["what the typing drew in its slow first frame", false], ["what was drawn in the frame after it", true]] as const)("%s is charged: %s", async (_, load) => {
  const day = await fieldOverControl();
  await day.evaluate((input, load) => {
    const draw = () => { document.getElementById("line")!.style.height = "60px"; };
    const busy = (ms: number) => { for (const end = performance.now() + ms; performance.now() < end;); };
    (input as HTMLInputElement).oninput = () => {
      if (!load) draw();
      busy(5);
      // Refused before it leaves the page: a read that lands without letting a frame in first.
      void fetch("https://").catch(() => busy(80));
      if (load) requestAnimationFrame(() => requestAnimationFrame(draw));
    };
  }, load);
  await day.fill("2026-10-26");
  await settle();
  expect((await page.evaluate(() => window.__shifts ?? [])).some(shift => shift.control)).toBe(load);
});

// A query whose key the typing replaced aborts its read: that read draws nothing, so it is no response landing under
// the hand. A read that failed did land: the page draws its failure.
test.each([["aborted", false], ["failed", true]] as const)("a read %s after typing: what the typing drew is a load: %s", async (how, load) => {
  const day = await fieldOverControl();
  let release!: () => void;
  const held = new Promise<void>(resolve => (release = resolve));
  await page.route("**/api/v1/superseded", async route => {
    await held;
    await route.abort("failed").catch(() => undefined);
  });
  await page.evaluate(() => {
    const read = new AbortController();
    Object.assign(window, { superseded: read, settled: fetch("/api/v1/superseded", { signal: read.signal }).catch(() => undefined) });
  });
  await day.fill("2026-10-26");
  if (how === "failed") release();
  await page.evaluate(async how => {
    const own = window as unknown as { superseded: AbortController; settled: Promise<void> };
    if (how === "aborted") own.superseded.abort();
    await own.settled;
    await new Promise(resolve => setTimeout(resolve, 50));
    document.getElementById("line")!.style.height = "60px";
  }, how);
  release();
  await settle();
  expect((await page.evaluate(() => window.__shifts ?? [])).some(shift => shift.control)).toBe(load);
  await page.unroute("**/api/v1/superseded");
});
