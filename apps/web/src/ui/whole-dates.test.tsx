// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { WholeDates } from "./whole-dates";

const line = (text: string) => renderToStaticMarkup(<p><WholeDates>{text}</WholeDates></p>);

test("every date in a sentence is one piece, the words around it stay as they are", () => {
  const html = line("Applies 2026-12-24 · checked 2026-12-23");
  expect(html).toMatch(/^<p><bdi>Applies <time class="[^"]+">2026-12-24<\/time> · checked <time class="[^"]+">2026-12-23<\/time><\/bdi><\/p>$/);
  expect(line("No date")).toBe("<p>No date</p>");
  const day = "2026-12-24";
  expect(renderToStaticMarkup(<WholeDates><b>{day}</b></WholeDates>)).toBe("<b>2026-12-24</b>");
});
