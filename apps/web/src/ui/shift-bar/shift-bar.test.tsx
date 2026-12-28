import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { ShiftBar, ShiftBarGroup, ShiftScale } from "./shift-bar";
import { cut } from "./cut";
import { loadCatalog, t } from "@console/i18n";

beforeAll(() => loadCatalog("en"));

test("recorded minutes outside the recognised ones are cut out as the hatched part", () => {
  expect(cut({ start: 472, end: 1150 }, [{ start: 480, end: 720 }, { start: 780, end: 1020 }])).toEqual([
    { start: 472, end: 480 },
    { start: 720, end: 780 },
    { start: 1020, end: 1150 },
  ]);
  const html = renderToStaticMarkup(<ShiftBar from={360} to={1260} scheduled={[{ start: 480, end: 1020 }]} recorded={[{ start: 472, end: 1150 }]} recognised={[{ start: 480, end: 1020 }]} />);
  expect(html).toContain('aria-hidden="true"');
});

const row = (start: number, end: number) => ({ label: "Kim", scheduled: [{ start, end }], recorded: [], recognised: [] });
test.each([
  ["a day", 540, 1080, ["0", "6", "12", "18", "24"]],
  ["a night into the next morning", 1320, 1860, ["0", "6", "12", "18", "24", "6"]],
])("the scale over the bars names every sixth hour of %s", (_, start, end, hours) => {
  const html = renderToStaticMarkup(<ShiftBarGroup rows={[row(start, end)]} formatTime={String} scaled><ShiftScale /><ShiftBar from={0} to={1440} {...row(start, end)} /></ShiftBarGroup>);
  expect([...html.matchAll(/<text[^>]*>(\d+)</g)].map(m => m[1])).toEqual(hours);
  expect(html).not.toContain(t("uiShiftBar.axis", { start: "0", end: String(Math.max(1440, end)) }));
  // Midnight stands at the same share of the scale as its line does in the bar.
  const share = 1440 / Math.max(1440, end);
  const midnight = [...html.matchAll(/<text x="([\d.]+)%"/g)][4]![1];
  expect(Number(midnight) / 100).toBeCloseTo(share, 5);
});

test.each([["to now", 860, [443]], ["alone", 417, [0]]])("an arrival without a clock-out is marked, and drawn %s", (_, end, widths) => {
  const html = renderToStaticMarkup(<ShiftBar from={0} to={1440} scheduled={[]} recorded={[]} recognised={[]} open={{ start: 417, end }} />);
  expect(html).toContain('x1="417" x2="417"');
  const drawn = [...html.matchAll(/<rect class[^>]* x="417"[^>]* width="(\d+)"/g)].map(m => Number(m[1]));
  expect(drawn).toEqual(widths);
});
