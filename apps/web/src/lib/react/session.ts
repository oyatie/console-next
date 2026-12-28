// Route guards over the signed-in session: who may see sign-in, passkey set-up and the app.
import { notFound, redirect } from "@tanstack/react-router";
import { logout, refresh, session } from "@console/api";
import { ownAddress } from "../own-address";
import { draftKey, foreignEntry, ownDocument, stampEntry } from "./draft-owner";

export { observeRouteReady } from "./route-href";

/** A session whose token and passkey state disagree cannot recover in place: sign out and sign in again. */
async function signInAgain(): Promise<never> {
  await logout();
  throw redirect({ to: "/login" });
}

/** The one page of somebody who has left; the server refuses them every other read. */
const FORMER_HOME = "/payslips";
const home = () => (session.claims?.platform ? "/platform" : "/");
let interrupted: { principal: string | null; href: string } | null = null;
let held = Boolean(session.token);
session.subscribe(() => {
  held ||= Boolean(session.token);
  if (interrupted?.principal !== session.principal) interrupted = null;
});
/** A page that held a session and has none was signed out: its address is not for whoever signs in next. */
export const heldSession = () => held;
const interruptedKey = () => session.principal && draftKey(session.principal, "session", "", "return");
function readInterrupted() {
  if (interrupted?.principal === session.principal) return interrupted;
  try {
    const key = interruptedKey();
    const href = key && sessionStorage.getItem(key);
    return href ? { principal: session.principal, href } : null;
  } catch { return null; }
}
/** Remember the current screen before consent or code sign-in unmounts its forms, or the link that led to sign-in. */
export function rememberInterrupted(href = location.pathname + location.search + location.hash) {
  interrupted = readInterrupted() ?? { principal: session.principal, href };
  try {
    const key = interruptedKey();
    if (key) sessionStorage.setItem(key, interrupted.href);
  } catch { return; /* Storage blocked: keep this tab's in-memory return URL. */ }
}
/** Only the interrupted account resumes its URL, including search and fragment; never one outside this app. */
export const consentDestination = () => ownAddress(readInterrupted()?.href ?? "") ?? home();

/** Runs once somebody is signed in: at once, or when the session a cold start restores or a sign-in begins arrives. */
export function whenSignedIn(run: () => void) {
  if (session.token) return run();
  const off = session.subscribe(() => { if (session.token) { off(); run(); } });
}

/** A reload loses the in-memory access token; the refresh cookie restores it. */
export async function ensureSession({ location }: { location: { pathname: string; href?: string; state?: object } }) {
  // A session that ended in use stays on its screen under the re-auth dialog (auth/IdleGuard.tsx).
  if (session.lost) return;
  // Cold restoration runs inside the shell, including held or failed refreshes.
  if (!session.token) return;
  if (session.principal) {
    // The router writes the address in the microtask before this one.
    await null;
    if (!ownDocument(session.principal)) return new Promise<never>(() => globalThis.location.reload());
    if (foreignEntry(session.principal, location.state)) throw redirect({ href: location.pathname, replace: true });
    stampEntry(session.principal);
  }
  if (session.stage === "enroll") throw redirect({ to: "/setup-passkey" });
  if (session.stage === "stale") return signInAgain();
  if (session.stage === "app" && !session.consentAccepted) {
    rememberInterrupted(location.href ?? location.pathname);
    throw redirect({ to: "/setup-passkey" });
  }
  interrupted = null;
  try {
    const key = interruptedKey();
    if (key) sessionStorage.removeItem(key);
  } catch { interrupted = { principal: session.principal, href: home() }; }
  if (session.claims?.former_until) {
    if (location.pathname === FORMER_HOME) return;
    throw redirect({ to: FORMER_HOME });
  }
  // Vendor-tier tokens are refused by tenant routes and vice versa; send each tier home.
  // My account (own passkeys, language) serves both tiers.
  if (location.pathname === "/account") return;
  const platformPath = location.pathname.startsWith("/platform");
  if (session.claims?.platform && !platformPath) throw redirect({ to: "/platform" });
  if (!session.claims?.platform && platformPath) throw notFound();
}

/** A signed-in session goes home instead of redeeming another principal's code over it. */
export function leaveSignInWhenSignedIn() {
  if (session.token && session.stage === "app") throw redirect({ to: home() });
}

/** Passkey set-up is only for a session that still has to enroll one or needs consent. */
export async function ensureEnrolling() {
  if (!session.token && !(await refresh())) throw redirect({ to: "/login" });
  if (session.stage === "app" && session.consentAccepted) throw redirect({ to: home() });
  if (session.stage === "stale") return signInAgain();
}
