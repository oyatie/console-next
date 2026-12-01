// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../../lib/query";

export type LocationConsentStatus = components["schemas"]["LocationConsentStatus"];
export type LocationConsentState = components["schemas"]["LocationConsentState"];

export const locationConsentStatusQuery = get("/api/v1/location-consent/status");

// No branch is sent: consent is one record per person, and the server records a first grant at the account's workplace.
export function grantLocationConsent() {
  return unwrap(api.POST("/api/v1/location-consent/grant", { body: {} }));
}

export function suspendLocationConsent() {
  return unwrap(api.POST("/api/v1/location-consent/suspend", { body: {} }));
}

export function resumeLocationConsent() {
  return unwrap(api.POST("/api/v1/location-consent/resume", { body: {} }));
}

export function withdrawLocationConsent() {
  return unwrap(api.POST("/api/v1/location-consent/withdraw", { body: {} }));
}
