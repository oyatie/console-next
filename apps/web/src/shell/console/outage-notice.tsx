// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useEffect, useSyncExternalStore, type ReactNode } from "react";
import { i18n, loadCatalog } from "@console/i18n";
import { healthStatus, pickLocalized, STATUS_PAGE_URL } from "../../features/health/api/active-status";
import { chunk } from "../../lib/chunk-guard";
import { StatusPageLink } from "../../ui/live/status-page-link";

// Its words are in the screen catalog, which sign-in does not wait for.
const OutageBanner = lazy(() => chunk(() => Promise.all([import("../../ui/live/outage-banner"), loadCatalog()])).then(([m]) => ({ default: m.OutageBanner })));

/** The outage that the public status file reports, for as long as its reader is mounted. */
export function OutageNotice() {
  const locale = useSyncExternalStore(i18n.subscribe, () => i18n.locale, () => i18n.locale);
  const { outage, retrying } = useSyncExternalStore(healthStatus.subscribe, healthStatus.get, healthStatus.get);
  return outage && (
    <Suspense fallback={null}>
      <OutageBanner
        severity={outage.severity}
        title={outage.title ? pickLocalized(outage.title, locale) : null}
        affected={outage.affected.map(item => pickLocalized(item, locale))}
        statusPageHref={STATUS_PAGE_URL}
        retrying={retrying}
        onRetry={() => void healthStatus.retry()}
      />
    </Suspense>
  );
}

/** A sign-in the server did not answer: the reported outage says why, else what failed and the way to the status page. */
export function UnansweredSignIn({ children }: { children: ReactNode }) {
  const outage = useSyncExternalStore(healthStatus.subscribe, () => healthStatus.get().outage, () => null);
  useEffect(() => healthStatus.mount(true), []);
  return outage ? <OutageNotice /> : <>{children}<StatusPageLink /></>;
}
