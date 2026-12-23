import { expect, type Browser } from "@playwright/test";
import { tenantNameField, tenantOnboardSubmit, tenantSlugField, firstSignIn, go, takeCode, unique, vendorPage } from "../flows";

/** A new tenant opened by the vendor, and its ops account signed in for the first time: an empty setup phase. */
export async function openTenant(browser: Browser, slug: string, name: string, locale?: string) {
  return (await openTenantWithSlug(browser, slug, name, locale)).tenant;
}

/** Return the generated slug for tests that enroll an optional module on their own tenant. */
export async function openTenantWithSlug(browser: Browser, prefix: string, name: string, locale?: string) {
  const slug = unique(prefix);
  const v = await vendorPage(browser);
  await go(v, "/platform");
  await expect(v.getByRole("button", { name: "고객 계정 개설" })).toBeVisible();
  await v.getByRole("button", { name: "고객 계정 개설" }).click();
  await tenantNameField(v).fill(name);
  await tenantSlugField(v).fill(slug);
  await tenantOnboardSubmit(v).click();
  const tenant = await firstSignIn(browser, await takeCode(v), undefined, false, locale ? { locale } : {});
  return { tenant, slug };
}
