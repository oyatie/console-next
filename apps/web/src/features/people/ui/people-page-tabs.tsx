// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useRouteContext, useRouter } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { useTabSearch } from "../../../lib/react/use-tab-search";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal, type AccessRequirement } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { PageTabs } from "../../../ui/tabs/page-tabs";
import { PEOPLE_TABS, type PeopleTab } from "../domain/people-tabs";

/** Shared People navigation tabs: Roster (/people), My team (/team when accessible), Appointments (/people/appointments), and Exits. */
export function PeoplePageTabs({
  current,
  onRoute = "/people",
}: {
  current: PeopleTab;
  onRoute?: "/people" | "/people/appointments";
}) {
  const tabs = useTabSearch(PEOPLE_TABS);
  const navigate = useNavigate();
  const router = useRouter();
  const access = useQuery(myAccessQuery);
  const context = useRouteContext({ strict: false }) as { peopleAccess?: { team?: AccessRequirement } };
  const teamNeed = context.peopleAccess?.team ?? operationAccess["GET /api/v1/employees"];
  const canTeam = Boolean(access.data && accessRefusal(access.data, teamNeed) === null);
  const items = [
    { id: "roster", label: t("roster.page.roster") },
    ...(canTeam ? [{ id: "team", label: t("team.title") }] : []),
    { id: "appointments", label: t("roster.page.appointments") },
    { id: "exits", label: t("roster.page.exits") },
  ];

  const href = (id: string) => {
    if (id === "team") return router.buildLocation({ to: "/team" }).href;
    if (id === "appointments") return router.buildLocation({ to: "/people/appointments" }).href;
    if (onRoute === "/people") return tabs.href(id);
    if (id === "exits") return router.buildLocation({ to: "/people", search: { tab: "exits" } }).href;
    return router.buildLocation({ to: "/people", search: {} }).href;
  };

  const onSelect = (id: string) => {
    if (id === "team") {
      void navigate({ to: "/team" });
      return;
    }
    if (id === "appointments") {
      void navigate({ to: "/people/appointments" });
      return;
    }
    if (onRoute === "/people") {
      tabs.onSelect(id);
      return;
    }
    if (id === "exits") {
      void navigate({ to: "/people", search: { tab: "exits" } });
      return;
    }
    void navigate({ to: "/people", search: {} });
  };

  return <PageTabs label={t("roster.head.title")} items={items} selected={current} href={href} onSelect={onSelect} />;
}
