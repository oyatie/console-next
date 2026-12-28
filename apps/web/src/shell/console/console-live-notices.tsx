// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useEffect, useSyncExternalStore } from "react";
import { session } from "@console/api";
import { t } from "@console/i18n";
import { healthStatus, STATUS_PAGE_URL } from "../../features/health/api/active-status";
import { chunk, localChunk } from "../../lib/chunk-guard";
import { OutageNotice } from "./outage-notice";
import s from "./shell.module.css";

const stalenessBar = () => import("../../ui/live/staleness-bar");
const StalenessBar = lazy(() => chunk(stalenessBar()).then(m => ({ default: m.StalenessBar })));

export function ConsoleLiveNotices({ active }: { active: boolean }) {
  const notices = useSyncExternalStore(healthStatus.subscribe, healthStatus.get, healthStatus.get);
  // The staleness notice's chunk is fetched while the network is there: the notice says it has gone, when none can be.
  useEffect(() => {
    if (active) void localChunk(stalenessBar()).catch(() => undefined);
    return healthStatus.mount(active);
  }, [active]);

  const showOutage = active && notices.outage !== null;
  // An ended session cuts the stream: the re-auth dialog says why, and a notice drawn under it would push the kept screen down.
  const lost = useSyncExternalStore(session.subscribe, () => session.lost, () => session.lost);
  const showStale = active && !lost && notices.stale;
  if (!showOutage && !showStale) return null;

  return (
    <section aria-label={t("live.noticesLabel")} className={s.noticesArea}>
      {showOutage && <OutageNotice />}
      {showStale ? (
        <Suspense fallback={null}>
          <StalenessBar lastEventAt={notices.lastEventAt} statusPageHref={notices.unverified ? STATUS_PAGE_URL : undefined} />
        </Suspense>
      ) : null}
    </section>
  );
}
