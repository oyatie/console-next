// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap, type components } from "@console/api";
import { get } from "../../lib/query";

import type { Listing, ListingInput, ListingPatch } from "./domain/listing-input";
export type { Listing, ListingInput, ListingPatch } from "./domain/listing-input";

type Schema = components["schemas"];

export type Inquiry = Schema["CustomerInquiryView"];
export const listingPath = "/api/v1/sales/listings";
export const inquiryPath = "/api/v1/sales/inquiries";
export const listingQuery = (
  offset: number,
  kind?: Listing["kind"],
  condition?: Listing["condition"],
  listing_type?: Listing["listing_type"],
) => get(listingPath, { params: { query: { offset, limit: 25, kind, condition, listing_type } } });
export const inquiryQuery = (offset: number, status?: Inquiry["status"]) =>
  get(inquiryPath, { params: { query: { offset, limit: 25, status } } });
const headers = (key: string) => ({ "Idempotency-Key": key });
export const createListing = (body: ListingInput, key: string) =>
  unwrap(api.POST("/api/v1/sales/listings", { body, headers: headers(key) }));
export const updateListing = (id: string, body: ListingPatch, key: string) =>
  unwrap(api.PATCH("/api/v1/sales/listings/{id}", { params: { path: { id } }, body, headers: headers(key) }));
export const archiveListing = (id: string, key: string) =>
  unwrap(api.DELETE("/api/v1/sales/listings/{id}", { params: { path: { id } }, headers: headers(key) }));
export const updateInquiry = (id: string, status: Inquiry["status"], key: string) =>
  unwrap(
    api.PATCH("/api/v1/sales/inquiries/{id}", {
      params: { path: { id } },
      body: { status },
      headers: headers(key),
    }),
  );
