// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, type ReactNode } from "react";
import { CatchBoundary, useLocation, useMatches, useRouterState } from "@tanstack/react-router";
import { CrashScreen } from "../lib/react/crash-screen";
import { RouteFrame } from "../lib/react/route-ready";
import { ReadSkeleton } from "../ui/skeleton/skeleton";
import { ConsoleShellLazy } from "../experience/pack";
import { screen } from "../lib/fonts";
import { useFormerUntil } from "../lib/react/former";

const FormerShell = lazy(screen(() => import("./former-shell")));

/** Keep application chrome outside the router's pending screen boundary. */
export function RootShell({ children }: { children: ReactNode }): ReactNode {
  const inApp = useMatches({ select: matches => matches.some(match => match.routeId === "/app") });
  const href = useLocation({ select: location => location.href });
  const loading = useRouterState({ select: state => state.isLoading });
  const pending = useMatches({ select: matches => matches.some(match => match.status === "pending") }) && loading;
  const former = useFormerUntil();
  return <RouteFrame>{inApp ? <CatchBoundary getResetKey={() => href} errorComponent={CrashScreen}>
    <Suspense fallback={<ReadSkeleton />}>{former ? <FormerShell>{children}</FormerShell> : <ConsoleShellLazy pending={pending}>{children}</ConsoleShellLazy>}</Suspense>
  </CatchBoundary> : children}</RouteFrame>;
}
