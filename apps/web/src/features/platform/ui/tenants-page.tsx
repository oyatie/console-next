import type { View } from "../domain/tenants";
import { PlatformConsole } from "./platform-console";

/** The URL holds what a support ticket links to: the tenant, the search and the view. */
export type TenantsSearch = { sel?: string; q?: string; view?: Exclude<View, "active"> };

/** Vendor tier: every tenant, a panel per tenant for its lifecycle, and onboarding with a one-time first-admin code. */
export function TenantsPage() {
  return <PlatformConsole />;
}
