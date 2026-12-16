// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { FORMATS, complete, parseWith } from "../../../lib/pure/formats";
import { EMPTY } from "../domain/register";
import { RegisterPerson } from "./register-person";

beforeAll(() => loadCatalog("ko"));

test("RRN entry has thirteen digits, a separator, and no client checksum", () => {
  const format = FORMATS["rrn" as keyof typeof FORMATS];
  expect(format).toBeDefined();
  expect(format).not.toHaveProperty("warnings");
  expect(format.min).toBe(13);
  expect(format.max).toBe(13);
  expect(complete(format, "0".repeat(12))).toBe(false);
  expect(complete(format, "0".repeat(13))).toBe(true);
  expect(parseWith(format, "０".repeat(14))).toBe("0".repeat(13));
  expect(format.display("0".repeat(13))).toBe(`${"0".repeat(6)}-${"0".repeat(7)}`);
});

test("registration takes the number, labelled by the kind its 7th digit names, and makes no unserved promise", () => {
  const person = (digits: string) => renderToStaticMarkup(<RegisterPerson d={EMPTY} set={() => {}} shown={new Set()} idNumber={digits} onIdNumber={() => {}} />);
  const labelled = (html: string, id: Parameters<typeof t>[0]) => html.includes(`>${t(id)}<`);
  for (const digits of ["", "900101"]) expect(labelled(person(digits), "register.rrn")).toBe(true);
  // The citizen's label is the start of the label for either number, so each is checked whole, between tags.
  expect([labelled(person("9001011"), "enum.idType.RRN"), labelled(person("9001011"), "register.rrn")]).toEqual([true, false]);
  expect([labelled(person("8503155"), "enum.idType.ARC"), labelled(person("8503155"), "register.rrn")]).toEqual([true, false]);
  expect(person("9001011234567")).toContain('value="900101-1234567"');
  expect(person("")).not.toContain("법적 근거 확인 중");
  // Someone who cannot record a number (no handler from the sheet) is not offered the field at all.
  expect(renderToStaticMarkup(<RegisterPerson d={EMPTY} set={() => {}} shown={new Set()} />)).not.toContain(`>${t("register.rrn")}<`);
});
