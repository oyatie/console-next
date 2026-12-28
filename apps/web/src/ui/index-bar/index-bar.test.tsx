// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { IndexBar } from "./index-bar";

const ITEMS = [
  { id: "A", label: "A" },
  { id: "B", label: "B" },
  { id: "C", label: "C", disabled: true },
] as const;

test("IndexBar marks the active letter with aria-pressed=true only", () => {
  const html = renderToStaticMarkup(
    <IndexBar
      label="Letter index"
      items={ITEMS}
      active="B"
      onSelect={() => {}}
      range="1–20 / 42"
      prev={{ label: "Previous", disabled: true, onPress: () => {} }}
      next={{ label: "Next", onPress: () => {} }}
    />,
  );
  expect(html).not.toContain("aria-current");
  expect(html.match(/aria-pressed="true"/g)).toHaveLength(1);
  expect(html).toContain('aria-pressed="true">B</button>');
  expect(html).toContain('aria-pressed="false">A</button>');
  expect(html).toContain('aria-pressed="false" disabled="">C</button>');
  expect(html).toContain("1–20 / 42");
});

test("IndexBar keeps every letter unpressed when no letter is active", () => {
  const html = renderToStaticMarkup(
    <IndexBar label="Index" items={ITEMS} active={null} onSelect={() => {}} />,
  );
  expect(html).not.toContain("aria-current");
  expect(html.match(/aria-pressed="false"/g)).toHaveLength(3);
});

test("IndexBar without letters keeps the count and says nothing of letters", () => {
  const html = renderToStaticMarkup(<IndexBar label="Index" items={[]} active={null} onSelect={() => {}} range="42 people" />);
  expect(html).toContain("42 people");
  expect(html).not.toContain("<button");
  expect(html).not.toContain(">Index<");
});
