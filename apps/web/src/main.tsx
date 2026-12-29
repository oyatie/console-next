import { lazy, StrictMode, Suspense, type ReactNode } from "react";
import { createRoot, type Root as DocumentRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createRouter, lazyRouteComponent, RouterProvider, useRouterState } from "@tanstack/react-router";
import { useSyncExternalStore } from "react";
import { I18nProvider } from "react-aria-components";
import { ApiError, configure, session } from "@console/api";
import { webPlatform } from "@console/api/web";
import { i18n, loadCatalog } from "@console/i18n";
import { ahead, crashed, followMoves, loaded, started } from "./lib/chunk-guard";
import { STATUS_PAGE_URL } from "./lib/live/status-origin";
import { CrashScreen } from "./lib/react/crash-screen";
import { STALE_TIME_MS } from "./lib/freshness";
import { queryDefaults } from "./lib/react/query-defaults";
import { fetchLive, sessionStream, streamReady } from "./lib/live/session-stream";
import { ReadSkeleton } from "./ui/skeleton/skeleton";
import { startSession } from "./lib/session-start";
import { opening } from "./lib/opening";
import { initLocale } from "./shell/locale";
import { IDLE_EXPIRED, watchSession } from "./auth/idle";
import { emptyDocument } from "./auth/taken-over";
import { pauseAutofill } from "./auth/sign-in-id";
import { loadPack } from "./experience/pack";
import { app, login } from "./routes/app";
import { routeTree } from "./routes/tree";
import "./app.css";
import { prepareFonts, bootScreen } from "./lib/fonts";

// Every static import is in: from here a failed chunk is a lazy one (public/chunk-guard.js).
started(STATUS_PAGE_URL);
configure(webPlatform);

initLocale();

// Session warning UI loads beside the router without adding to the entry bundle.
const IdleGuard = lazy(() => bootScreen(() => import("./auth/IdleGuard"))().then((m) => ({ default: m.IdleGuard })));

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: STALE_TIME_MS,
      // Decision #27: no refresh loops. Shown reads are re-read when the event stream says they changed (lib/live),
      // not on a timer or reconnect. Refusals are answers, not transient faults (lib/react/query-defaults).
      ...queryDefaults,
    },
  },
});

// Screens, sign-in and shell are lazy; only loading and recovery copy ships in the entry.
const router = createRouter({
  routeTree: routeTree,
  context: { queryClient },
  defaultPreload: "intent",
  scrollRestoration: true,
  // Paint resolved parents while a screen chunk loads, retaining the shell and its session observers.
  defaultPendingComponent: function PendingScreen(): ReactNode {
    // A pending parent must retain the leaf's record or form loading shape.
    const Pending = useRouterState({ select: state => state.matches.map(match => router.routesById[match.routeId]?.options.pendingComponent).findLast(Boolean) }) ?? ReadSkeleton;
    return <Pending />;
  },
  defaultPendingMs: 0,
  defaultPendingMinMs: 0,
  defaultNotFoundComponent: lazyRouteComponent(bootScreen(() => import("./routes/not-found")), "NotFound"),
  // A render error, or a lazy chunk still missing after the one reload (lib/chunk-guard). The button fetches
  // index.html afresh: a plain reload may revalidate a stale cached one that names the same missing chunks.
  defaultErrorComponent: ({ error }) => <CrashScreen error={error} />,
});

let shell: typeof import("./shell/first-reads") | undefined;
// The page being opened asks for its session and its code at once, not one after the other.
const [opened] = router.getMatchedRoutes(location.pathname);
if (opened.some(route => route.id === app.id)) {
  startSession();
  void ahead(loadPack);
  void ahead(fetchLive);
  void ahead(() => import("./shell/first-reads").then(module => (shell = module)));
}
for (const route of opened) void router.loadRouteChunk(route)?.catch(() => undefined);

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}

// Cached data belongs to one principal: a sign-out or another person's sign-in drops it, menu grants
// included. A session that ends in use keeps screens and drafts for re-auth in place (auth/idle.ts).
let root: DocumentRoot | undefined;
watchSession(queryClient, () => {
  if (router.state.location.pathname !== "/login") void router.navigate({ to: "/login" });
}, (elsewhere) => root && emptyDocument(root, elsewhere));

// The shell's one event stream follows the principal (registered after watchSession, so a new principal's
// cache is already dropped when it opens). Full tenant and platform sessions use their own readers.
// An enrollment session and somebody who has left do not stream; a lost session keeps its stream until re-auth decides.
const setStreamActive = sessionStream(queryClient);
let streaming: string | null = null;
// A sign-out (not a session lost in use), or a reload after the server ended the session for inactivity, pauses the
// sign-in field's autofill in this tab (auth/sign-in-id.ts): nobody is signed back in by the first suggestion.
let signedIn = false;
let consentAccepted = false;
session.subscribe(() => {
  if (session.lost) return;
  const needsConsent = consentAccepted && !session.consentAccepted && Boolean(session.token);
  consentAccepted = session.consentAccepted;
  if (needsConsent) void router.invalidate();
  if ((signedIn && !session.token) || session.ended === IDLE_EXPIRED) pauseAutofill();
  signedIn = Boolean(session.token);
  const next = session.token ? (session.claims?.sub ?? null) : null;
  const streams = next && session.stage === "app" && session.consentAccepted && !session.handover && !session.claims?.former_until ? next : null;
  if (streams === streaming) return;
  streaming = streams;
  if (streams) {
    // A consent refusal must not survive acceptance when failed reads do not retry on mount.
    void queryClient.resetQueries({ predicate: q => q.state.error instanceof ApiError && q.state.error.code === "privacy_consent_required" });
    // Consent review can miss change frames; shown data re-reads after acceptance.
    void queryClient.invalidateQueries({ refetchType: "none" });
  }
  setStreamActive(Boolean(streams));
  if (streams && streamReady.get()) shell?.firstReads(queryClient);
});

/** Re-renders the app when the locale changes; server data is refetched in the new language. */
function Root() {
  const locale = useSyncExternalStore(i18n.subscribe, () => i18n.locale);
  const signingIn = useRouterState({ router, select: state => state.location.pathname === login.fullPath });
  return (
    <QueryClientProvider client={queryClient}>
      {/* React Aria's own strings (tree chevrons, dismiss buttons, combobox announcements) follow the app locale. */}
      <I18nProvider locale={locale === "ko" ? "ko-KR" : "en-US"}>
        <RouterProvider router={router} key={locale} />
        <Suspense fallback={null}>
          <IdleGuard signingIn={signingIn} onCodeSignIn={() => void router.navigate({ to: login.fullPath, search: { code: true } })} />
        </Suspense>
      </I18nProvider>
    </QueryClientProvider>
  );
}
i18n.subscribe(() => void queryClient.invalidateQueries());

followMoves(router);

// The first route resolved and the screen catalog is in: this build loads, so a later deploy may reload once again.
const resolved = new Promise<void>((done) => {
  const off = router.subscribe("onResolved", () => {
    off();
    opening.first = false;
    done();
  });
});
void Promise.all([resolved, loadCatalog()]).then(loaded, () => undefined);

// An error no boundary caught unmounts the whole tree (e.g. the re-auth dialog's chunk, beside the router): the
// static error screen instead of a blank page.
void prepareFonts().then(() => {
  root = createRoot(document.getElementById("root")!, {
    onUncaughtError: (error) => {
      reportError(error);
      crashed();
    },
  });
  root.render(
    <StrictMode>
      <Root />
    </StrictMode>,
  );
});
