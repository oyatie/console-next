// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog } from "@console/i18n";
import { ChainStepper, type ChainStep } from "./chain-stepper";

beforeAll(() => loadCatalog("ko"));
const step = (n: number, state: ChainStep["state"]): ChainStep => ({ key: String(n), who: `결재자${n}`, state });
const six = [step(1, "done"), step(2, "done"), step(3, "done"), step(4, "current"), step(5, "waiting"), step(6, "waiting")];

test("chips use DS Chip, keep the current step in view, and announce hidden steps without raw title tooltips", () => {
  const html = renderToStaticMarkup(<ChainStepper variant="chips" steps={six} />);
  expect(html.match(/<li/g)).toHaveLength(4);
  expect(html.match(/aria-current="step"/g)).toHaveLength(1);
  expect(html).not.toContain("title=");
  expect(html).toContain('class="chip chip--info');
  const current = html.slice(html.indexOf('aria-current="step"'));
  expect(current.slice(0, current.indexOf("</li>"))).toContain("지금 단계:");
  expect(current.slice(0, current.indexOf("</li>"))).toContain("결재자4");
  expect(html).toContain("+3");
  // Every step in the chain — including hidden ones — stays accessible in DOM text without relying on title=.
  for (const n of [1, 2, 3, 4, 5, 6]) expect(html).toContain(`결재자${n}`);
});

test("a short chain shows every step and no overflow count", () => {
  const html = renderToStaticMarkup(<ChainStepper variant="chips" steps={six.slice(2, 5)} />);
  expect(html.match(/<li/g)).toHaveLength(3);
  expect(html).not.toContain("+");
  expect(html).not.toContain("title=");
});

test("vertical and horizontal steppers render explicit Check and X glyphs for done and failed states", () => {
  const mixed = [step(1, "done"), step(2, "current"), step(3, "failed"), step(4, "waiting")];
  const verticalHtml = renderToStaticMarkup(<ChainStepper steps={mixed} />);
  expect(verticalHtml.match(/<li/g)).toHaveLength(4);
  expect(verticalHtml).toContain('data-orientation="vertical"');
  expect(verticalHtml).not.toContain("title=");
  // Done and failed steps render aria-hidden SVG glyphs instead of relying on color alone.
  expect(verticalHtml.match(/<svg[^>]*aria-hidden="true"/g)).toHaveLength(2);

  const horizontalHtml = renderToStaticMarkup(<ChainStepper orientation="horizontal" steps={mixed} />);
  expect(horizontalHtml).toContain('data-orientation="horizontal"');
  expect(horizontalHtml.match(/<li/g)).toHaveLength(4);
});
