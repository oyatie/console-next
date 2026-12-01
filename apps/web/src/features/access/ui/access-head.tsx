import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useRouterState } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { PageHead } from "../../../ui/page-head/page-head";
import { PhaseLine } from "../../../ui/page-head/phase-line";
import { tabClass } from "../../../ui/tabs/tab-class";
import { TabCount, TabNav } from "../../../ui/tabs/tabs";
import { grantsQuery, meQuery, opsQuery, rolesQuery } from "../api";

/**
 * The access page head: title, the phase line (grants wait for go-live while SETUP lasts) and the served views, the
 * first two with their counts (mockup M1). A person's access sits under the grants view. `sub` is the view's lede.
 */
export function AccessNavTabs({ failed = false }: { failed?: boolean }) {
  const me = useQuery(meQuery);
  const roles = useQuery(rolesQuery);
  const grants = useQuery(grantsQuery());
  const ops = useQuery(opsQuery);
  const path = useRouterState({ select: (r) => r.location.pathname });
  const phase = !me.error ? me.data?.phase : undefined;
  const isFailed = failed || !!(me.error || roles.error || grants.error);
  const opsAccount = !ops.error ? ops.data?.account_id : undefined;
  const opsSettled = !(ops.isPending && ops.failureCount === 0);
  // The ops tab lands in front of the policy and check tabs: they wait for its read, retries included, so an answer
  // that comes on a retry never pushes them aside either.
  const canEditPolicy = Boolean(
    !ops.isPending &&
    me.data &&
      (me.data.is_ops ||
        me.data.entries?.some(
          (e) =>
            e.domain === "access" &&
            e.level === "edit" &&
            e.scope.kind === "TENANT" &&
            e.enforcement === "ENFORCED",
        )),
  );
  return (
    <TabNav label={t("access.nav")} overflow="scroll">
      {/* Held empty until the count lands, so the tabs never move under a pointer. */}
      <Link to="/access/roles" className={tabClass}>{t("access.nav.roles")}<TabCount>{isFailed ? undefined : roles.data?.items.length}</TabCount></Link>
      <Link to="/access/grants" className={tabClass} aria-current={opsSettled && path.startsWith("/access/people/") && path !== `/access/people/${ops.data?.account_id}` ? "page" : undefined}>{t("access.nav.grants")}<TabCount>{isFailed ? undefined : grants.data?.items.length}</TabCount></Link>
      <Link to={phase === "OPERATING" ? "/access/review" : "/access/ready"} className={tabClass}>{t(phase === "OPERATING" ? "access.nav.review" : "access.nav.ready")}</Link>
      {opsAccount && <Link to="/access/people/$accountId" params={{ accountId: opsAccount }} className={tabClass}>{t("access.nav.ops")}</Link>}
      {canEditPolicy && <Link to="/access/policies" className={tabClass}>{t("access.nav.policies")}</Link>}
      {canEditPolicy && <Link to="/access/check" className={tabClass}>{t("access.nav.check")}</Link>}
    </TabNav>
  );
}

export function AccessHead({ actions, sub, lede, failed: pageFailed = false }: { actions?: ReactNode; sub?: ReactNode; lede?: ReactNode; failed?: boolean }) {
  const me = useQuery(meQuery);
  const roles = useQuery(rolesQuery);
  const grants = useQuery(grantsQuery());
  const phase = !me.error ? me.data?.phase : undefined;
  const failed = pageFailed || !!(me.error || roles.error || grants.error);
  return (
    <PageHead
      title={t("access.title")}
      meta={phase && <PhaseLine phase={phase === "SETUP" ? "setup" : "operating"}>{t(phase === "SETUP" ? "access.phase.setup" : "access.phase.operating")}</PhaseLine>}
      tools={failed ? undefined : actions}
      sub={sub ?? lede}
      tabs={<AccessNavTabs failed={failed} />}
    />
  );
}
