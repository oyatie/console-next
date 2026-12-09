// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { expectAxe, fits } from "../a11y";
import { AT, authz, failure, id } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { mockScreen } from "../mock/screen";
import { faultAttempts } from "./fault-clock";
import type { SalesState } from "./sales";
import { salesScreens } from "./registry";

type S = components["schemas"];

test.beforeAll(() => loadCatalog("ko"));

const sampleInquiry: S["CustomerInquiryView"] = {
  id: id(901),
  name: "Dana Park",
  phone: "010-1234-5678",
  topic: "USED_SALES",
  location: "Busan",
  message: "Request quote for electric forklift",
  listing_id: null,
  status: "NEW",
  created_at: AT,
  updated_at: AT,
};

const sampleListing: S["SalesListingView"] = {
  id: id(902),
  equipment_id: null,
  kind: "ELECTRIC",
  condition: "USED",
  model_name: "FB25-9",
  capacity_milli: 2500,
  model_year: 2024,
  usage_hours: 1200,
  price_won: 18_500_000,
  badge: "Inspected",
  usage_label: "Low hours",
  condition_label: "Grade A",
  availability: "Immediate",
  location: "Busan",
  description: "Warehouse electric unit",
  listing_type: "SALE",
  status: "DRAFT",
  sort_weight: 0,
  created_at: AT,
  updated_at: AT,
  media: [],
};

const salesCapability = {
  feature: "served_sales_manage",
  permission: "allow" as const,
  org_wide: true,
  branch_scope: { kind: "all" as const },
  scoped: false,
};

for (const screen of salesScreens) {
  for (const state of Object.keys(screen.states) as SalesState[]) {
    for (const width of [1440, 390]) {
      test(`Console ${screen.key}: ${state} at ${width}px @ui-state`, async ({ page }) => {
        const errors: string[] = [];
        page.on("pageerror", error => errors.push(error.message));
        await page.setViewportSize({ width, height: 900 });
        await page.addInitScript(expKey => {
          localStorage.setItem(expKey, "console");
        }, EXPERIENCE_KEY);

        const fixture = await mockScreen(page, screen, state === "failed" ? "failed" : "populated");
        await mockRoute(page, "get", "/api/v1/me/authz", {
          status: 200,
          json: { ...authz, capabilities: [...authz.capabilities, salesCapability] },
        });

        let releaseRead!: () => void;
        const heldRead = new Promise<void>(resolve => {
          releaseRead = resolve;
        });
        let attempts = 0;

        await mockRoute(page, "get", "/api/v1/sales/inquiries", async () => {
          if (screen.key === "sales-inquiries") attempts++;
          if (screen.key === "sales-inquiries" && state === "loading") await heldRead;
          if (screen.key === "sales-inquiries" && state === "failed") {
            return { status: 503, json: failure("service_unavailable") };
          }
          if (screen.key === "sales-inquiries" && state === "refused") {
            return { status: 403, json: failure("forbidden") };
          }
          const items = screen.key === "sales-inquiries" && state === "populated" ? [sampleInquiry] : [];
          return { status: 200, json: { items, total: items.length, limit: 25, offset: 0 } };
        });

        await mockRoute(page, "get", "/api/v1/sales/listings", async () => {
          if (screen.key === "sales-listings") attempts++;
          if (screen.key === "sales-listings" && state === "loading") await heldRead;
          if (screen.key === "sales-listings" && state === "failed") {
            return { status: 503, json: failure("service_unavailable") };
          }
          if (screen.key === "sales-listings" && state === "refused") {
            return { status: 403, json: failure("forbidden") };
          }
          const items = screen.key === "sales-listings" && state === "populated" ? [sampleListing] : [];
          return { status: 200, json: { items, total: items.length, limit: 25, offset: 0 } };
        });

        try {
          await page.goto(screen.path);
          const main = page.getByRole("main");
          const heading = screen.key === "sales-inquiries" ? t("sales.inquiries") : t("sales.listings");
          await expect(main.getByRole("heading", { level: 1, name: heading, exact: true })).toBeVisible();

          if (state === "loading") {
            await expect(main.locator('[aria-busy="true"]').last()).toBeVisible();
            await fits(page, `${screen.key}/loading/${width}`);
            await expectAxe(page, `${screen.key}/loading/${width}`);
            releaseRead();
            const emptyTitle = screen.key === "sales-inquiries" ? t("sales.emptyInquiries") : t("sales.emptyListings");
            await expect(main.getByRole("heading", { name: emptyTitle, exact: true })).toBeVisible();
          } else if (state === "failed") {
            await expect(main.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible({
              timeout: 20_000,
            });
            expect(attempts).toBe(faultAttempts);
            await fits(page, `${screen.key}/failed/${width}`);
            await expectAxe(page, `${screen.key}/failed/${width}`);
          } else if (state === "refused") {
            await expect(main.getByRole("region", { name: t("common.denied.title.plain"), exact: true })).toBeVisible();
            await fits(page, `${screen.key}/refused/${width}`);
            await expectAxe(page, `${screen.key}/refused/${width}`);
          } else if (state === "empty") {
            const emptyTitle = screen.key === "sales-inquiries" ? t("sales.emptyInquiries") : t("sales.emptyListings");
            await expect(main.getByRole("heading", { name: emptyTitle, exact: true })).toBeVisible();
            await fits(page, `${screen.key}/empty/${width}`);
            await expectAxe(page, `${screen.key}/empty/${width}`);
          } else {
            const rowText = screen.key === "sales-inquiries" ? sampleInquiry.name : sampleListing.model_name;
            await expect(main.getByRole("row").filter({ hasText: rowText }).first()).toBeVisible();
            await fits(page, `${screen.key}/populated/${width}`);
            await expectAxe(page, `${screen.key}/populated/${width}`);
          }

          expect(errors).toEqual([]);
          expect(fixture.unexpected).toEqual([]);
        } finally {
          releaseRead();
          fixture.release();
        }
      });
    }
  }
}
