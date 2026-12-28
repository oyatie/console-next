import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { registerPrintHtml } from "./register-print";
import type { RegisterPage } from "../../../reference/statutory/api";

beforeAll(() => loadCatalog("ko"));

test("print data stays text, including hostile workplace names, headers and employee fields", () => {
  const page: RegisterPage = { workplace_name: '<script>"A&B"', as_of: "2026-10-11", headers: ["<img src=x onerror=alert(1)>", "Job"],
    items: [{ employee_id: "e1", missing: [], cells: ["<script>alert(1)</script>", "=1+1"] }], workplace_id: "w1", total: 1, next: null };
  const html = registerPrintHtml(page);
  expect(html).not.toContain("<script>");
  expect(html).not.toContain("<img");
  expect(html).toContain("&lt;script&gt;&quot;A&amp;B&quot;");
  expect(html).toContain("&lt;script&gt;alert(1)&lt;/script&gt;");
  expect(html).toContain("<td>=1+1</td>");
  // The paper says what it is and of which day: an office gets it without the screen it came from.
  expect(html).toMatch(new RegExp(`<h1[^>]*>${t("statutory.register")} · `));
  expect(html).toContain(`${t("statutory.asOf")} <time dateTime="2026-10-11">2026. 10. 11.</time>`);
});

test("a register that ends at a department says so, and a long word may break", () => {
  const long = "ABDULLAHMUHAMMADRAHMANBINSALLEH";
  const page: RegisterPage = { workplace_name: "Site", as_of: "2026-10-11", departments: ["Payroll desk", "Stores"], headers: ["Name", "Term", "Phone"],
    items: [{ employee_id: "e1", missing: [], cells: [long, "2026-01-01~2026-12-31", "010-1234-5678"] }], workplace_id: "w1", total: 1, next: null };
  const html = registerPrintHtml(page);
  expect(html).toContain(t("statutory.only", { names: "Payroll desk, Stores" }));
  expect(html).toContain(`<td>${long}</td>`);
  expect(html).toContain('<bdi class="whole">2026-01-01~</bdi><bdi class="whole">2026-12-31</bdi>');
  expect(html).toContain('<bdi class="whole">010-1234-5678</bdi>');
  expect(registerPrintHtml({ ...page, departments: undefined })).not.toContain(t("statutory.only", { names: "" }));
});
