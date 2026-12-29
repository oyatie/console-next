// SPDX-License-Identifier: LicenseRef-Proprietary
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { loadCatalog, t } from "@console/i18n";
import { bindAnnouncer } from "../../../lib/react/announce";
import { Button } from "../../../ui/button/button";
import { FormPattern } from "../../../ui/patterns/form";
import { myLeaveQuery } from "../api";
import { LeaveRequestPage } from "./leave-request-page";
import { LeaveQuestions } from "./other-days-answer";
import "../../../app.css";

await loadCatalog("ko");
document.documentElement.dataset.experience = "console";
bindAnnouncer(text => { document.body.dataset.announced = text; });

export function Asked() {
  const q = useQuery(myLeaveQuery);
  // As on the page: its title takes the focus of an answered card, and its form is not the card's.
  return <FormPattern q={q} head={{ title: t("leave.title"), titleId: "leave-request-title" }} summary={<LeaveQuestions items={q.data?.requests.items ?? []} />} sections={null} actions={<Button type="submit">{t("leave.title")}</Button>} onSubmit={() => { document.body.dataset.filed = "yes"; }} />;
}
createRoot(document.getElementById("root")!).render(
  <StrictMode><QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{location.search ? <LeaveRequestPage /> : <Asked />}</QueryClientProvider></StrictMode>,
);
