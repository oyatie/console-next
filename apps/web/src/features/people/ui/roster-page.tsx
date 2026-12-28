// SPDX-License-Identifier: LicenseRef-Proprietary
import { Suspense, type ReactNode } from "react";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { useCan } from "../../../reference/authz/ui/use-can";
import { NO_SELECTION, type Selection } from "../../../ui/long-table/selection";
import { RosterExport } from "./roster-export";
import { useRosterScreen } from "./use-roster-screen";
import { consoleRosterLayout, useRosterLayout } from "./use-roster-layout";

type RosterPageProps = { manage: boolean; switcher?: ReactNode; notice?: ReactNode; tabs?: ReactNode };

export function RosterPage({ switcher: _switcher, ...props }: RosterPageProps) {
  const screen = useRosterScreen();
  const can = useCan();
  const download = (sel: Selection) => <RosterExport manage={props.manage} query={screen.r.query} total={screen.r.total} sel={sel} shown={screen.view.shown} exited={screen.status === "EXITED"} />;
  // The head stands for the list as filtered, whoever is ticked, so a tick never moves it.
  const content = useRosterLayout(consoleRosterLayout, { ...props, screen, ...(can("excel_download") && { actions: download(NO_SELECTION), tickedActions: download(screen.sel) }) });
  return <Suspense fallback={<ReadSkeleton layout="list" />}>{content}</Suspense>;
}
