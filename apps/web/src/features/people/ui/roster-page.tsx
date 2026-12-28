// SPDX-License-Identifier: LicenseRef-Proprietary
import { Suspense, type ReactNode } from "react";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { useCan } from "../../../reference/authz/ui/use-can";
import { RosterExport } from "./roster-export";
import { useRosterScreen } from "./use-roster-screen";
import { consoleRosterLayout, useRosterLayout } from "./use-roster-layout";

type RosterPageProps = { manage: boolean; switcher?: ReactNode; notice?: ReactNode; tabs?: ReactNode };

export function RosterPage({ switcher: _switcher, ...props }: RosterPageProps) {
  const screen = useRosterScreen();
  const can = useCan();
  const content = useRosterLayout(consoleRosterLayout, { ...props, screen, actions: can("excel_download") && <RosterExport manage={props.manage} query={screen.r.query} total={screen.r.total} sel={screen.sel} shown={screen.view.shown} exited={screen.status === "EXITED"} /> });
  return <Suspense fallback={<ReadSkeleton layout="list" />}>{content}</Suspense>;
}
