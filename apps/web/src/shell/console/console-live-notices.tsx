// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useEffect, useSyncExternalStore, type ReactNode } from "react";
import { session } from "@console/api";
import { i18n, t } from "@console/i18n";
import { healthStatus, pickLocalized, STATUS_PAGE_URL } from "../../features/health/api/active-status";
import { chunk, localChunk, partMissing } from "../../lib/chunk-guard";
import { useHeldNavigation } from "../../lib/react/held-navigation";
import { LineStripContext } from "../../lib/react/line-strip-context";
import { useOnline } from "../../lib/react/use-online";
import s from "./shell.module.css";

const OutageBanner = lazy(() => chunk(() => import("../../ui/live/outage-banner")).then(m => ({ default: m.OutageBanner })));
const stalenessBar = () => import("../../ui/live/staleness-bar");
const StalenessBar = lazy(() => chunk(stalenessBar).then(m => ({ default: m.StalenessBar })));

/** The window's one place for a lost line or a part that could not be loaded, over the page (`children`), whose reads then stay quiet about it. `opening`: the page asked for is on its way. */
export function ConsoleLiveNotices({ active, opening, children }: { active: boolean; opening?: boolean; children?: ReactNode }) {
  const missing = useSyncExternalStore(partMissing.subscribe, partMissing.get, partMissing.get);
  const held = useHeldNavigation(missing);
  const locale = useSyncExternalStore(i18n.subscribe, () => i18n.locale, () => i18n.locale);
  const notices = useSyncExternalStore(healthStatus.subscribe, healthStatus.get, healthStatus.get);
  // The staleness notice's chunk is fetched while the network is there: the notice says it has gone, when none can be.
  useEffect(() => {
    void localChunk(stalenessBar()).catch(() => undefined);
  }, []);
  useEffect(() => healthStatus.mount(active), [active]);

  const showOutage = active && notices.outage !== null;
  // An ended session cuts the stream: the re-auth dialog says why, and a notice drawn under it would push the kept screen down.
  const lost = useSyncExternalStore(session.subscribe, () => session.lost, () => session.lost);
  const offline = !useOnline();
  const showStale = !lost && (offline || missing || (active && notices.stale));

  return <>
    {(showOutage || showStale) && <section aria-label={t("live.noticesLabel")} className={s.noticesArea}>
      {showOutage && notices.outage ? (
        <Suspense fallback={null}>
          <OutageBanner
            severity={notices.outage.severity}
            title={notices.outage.title ? pickLocalized(notices.outage.title, locale) : null}
            affected={notices.outage.affected.map(item => pickLocalized(item, locale))}
            statusPageHref={STATUS_PAGE_URL}
            retrying={notices.retrying}
            onRetry={() => void healthStatus.retry()}
          />
        </Suspense>
      ) : null}
      {showStale ? (
        <div className={s.lineArea} data-pinned-bar>
          <Suspense fallback={null}>
            <StalenessBar offline={offline} opening={held || opening} missing={missing} lastEventAt={notices.lastEventAt} statusPageHref={notices.unverified ? STATUS_PAGE_URL : undefined} />
          </Suspense>
        </div>
      ) : null}
    </section>}
    <LineStripContext value={true}>{children}</LineStripContext>
  </>;
}
