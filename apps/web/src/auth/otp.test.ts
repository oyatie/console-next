import { afterEach, beforeAll, expect, test } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { OTP_LENGTH } from "@console/api";
import { normalizeOtp } from "./sign-in-code";

beforeAll(() => Promise.all([loadCatalog("ko"), loadCatalog("en")]));
afterEach(() => i18n.set("ko"));

test("new codes fold case and grouping while legacy codes and cop_ operator tokens keep exact bytes", () => {
  expect(normalizeOtp(" abcde-fghjk\n")).toBe("ABCDE-FGHJK");
  expect(normalizeOtp(" aB3$-x_Z\n")).toBe("aB3$-x_Z");
  // A code holds none of these letters: they were read off paper as what they look like.
  expect(normalizeOtp("O1ilL-0000o")).toBe("01111-00000");
  expect(normalizeOtp("abc")).toHaveLength(3);
  expect(normalizeOtp("x".repeat(20)).replaceAll("-", "")).toHaveLength(OTP_LENGTH);
  const copToken = "cop_AbCdEf-0123_xyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
  expect(normalizeOtp(` ${copToken} \n`)).toBe(copToken);
  expect(normalizeOtp("cop_Short")).toBe("cop_Short");
});

test("the code hint uses the generated issuance length in both locales", () => {
  expect(t("auth.login.codeHint", { count: 3, length: OTP_LENGTH })).toContain(`3/${OTP_LENGTH}자`);
  i18n.set("en");
  expect(t("auth.login.codeHint", { count: 3, length: OTP_LENGTH })).toContain(`${OTP_LENGTH} characters`);
});
