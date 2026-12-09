// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { IndexBar } from "./index-bar";

const ITEMS = [
  { id: "A", label: "A" },
  { id: "B", label: "B" },
  { id: "C", label: "C", disabled: true },
] as const;

test("IndexBar marks the active letter with aria-current=true and aria-pressed=true", () => {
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
  expect(html.match(/aria-current="true"/g)).toHaveLength(1);
  expect(html).toContain('aria-pressed="true" aria-current="true">B</button>');
  expect(html).toContain('aria-pressed="false">A</button>');
  expect(html).toContain('aria-pressed="false" disabled="">C</button>');
  expect(html).toContain("1–20 / 42");
});

test("IndexBar omits aria-current when no letter is active", () => {
  const html = renderToStaticMarkup(
    <IndexBar label="Index" items={ITEMS} active={null} onSelect={() => {}} />,
  );
  expect(html).not.toContain("aria-current");
  expect(html.match(/aria-pressed="false"/g)).toHaveLength(3);
});
