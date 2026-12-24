// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { FORMATS } from "../../lib/pure/formats";
import { MaskedInput } from "./masked-field";

beforeAll(() => loadCatalog("ko"));

test("a concealed number shows its front part and hides the rest behind a show toggle", () => {
  const html = renderToStaticMarkup(<MaskedInput aria-label="Number" format={FORMATS.rrn} conceal={{ from: 7, mark: "●" }} value="9702152123456" onChange={() => {}} />);
  expect(html).toContain('value="970215-2●●●●●●"');
  expect(html).not.toContain("2123456");
  expect(html).toContain(`aria-label="${t("uiField.showNumber")}"`);
  expect(html).toContain('aria-pressed="false"');
});

test("without concealment the field shows every digit and draws no toggle", () => {
  const html = renderToStaticMarkup(<MaskedInput aria-label="Number" format={FORMATS.rrn} value="9702152123456" onChange={() => {}} />);
  expect(html).toContain('value="970215-2123456"');
  expect(html).not.toContain("aria-pressed");
});
