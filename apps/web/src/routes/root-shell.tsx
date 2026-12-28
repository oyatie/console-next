// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, type ReactNode } from "react";
import { CatchBoundary, useLocation, useMatches, useRouterState } from "@tanstack/react-router";
import { screen } from "../lib/fonts";
import { CrashScreen } from "../lib/react/crash-screen";
import { useFormerUntil } from "../lib/react/former";
import { useHandover } from "../lib/react/handover";
import { RouteFrame } from "../lib/react/route-ready";
import { ReadSkeleton } from "../ui/skeleton/skeleton";
import { ConsoleShellLazy } from "../experience/pack";

const FormerShell = lazy(screen(() => import("./former-shell").then((m) => ({ default: m.FormerShell }))));

const HandoverShell = lazy(screen(() => import("./handover-shell").then((m) => ({ default: m.HandoverShell }))));

/** Keep application chrome outside the router's pending screen boundary. */
export function RootShell({ children }: { children: ReactNode }): ReactNode {
  const inApp = useMatches({ select: matches => matches.some(match => match.routeId === "/app") });
  const href = useLocation({ select: location => location.href });
  const loading = useRouterState({ select: state => state.isLoading });
  const pending = useMatches({ select: matches => matches.some(match => match.status === "pending") }) && loading;
  const former = useFormerUntil();
  const handover = useHandover();
  const shell = former ? <FormerShell>{children}</FormerShell> : handover ? <HandoverShell /> : <ConsoleShellLazy pending={pending}>{children}</ConsoleShellLazy>;
  return <RouteFrame>{inApp ? <CatchBoundary getResetKey={() => href} errorComponent={CrashScreen}>
    <Suspense fallback={<ReadSkeleton />}>{shell}</Suspense>
  </CatchBoundary> : children}</RouteFrame>;
}
