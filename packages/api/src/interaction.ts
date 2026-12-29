// SPDX-License-Identifier: LicenseRef-Proprietary
/** A timer holds at most 2^31 - 1 ms (about 24.8 days) and fires at once past it: uncapped, a far wait runs in a loop. */
export const MAX_TIMER_MS = 2 ** 31 - 1;

// The server advances a session's activity only from `X-Last-Interaction` (the last real user input),
// so polls never keep an idle session alive. `skew` (server minus client clock, from responses' `Date`) keeps a
// slow PC clock from reading as idle.
let lastInteraction: { localTime: number; serverTime: number } | null = null;
let skew = 0;
/** Record both clocks at input, so a later response cannot move an earlier interaction. */
export const touch = (at = Date.now()) => void (lastInteraction = { localTime: at, serverTime: at + skew });
/** This context's last recorded input, on the client clock. */
export const lastTouch = () => lastInteraction?.localTime ?? null;
/** Learn the server clock from a response's `Date` header (second precision; the server clamps to its own now). */
export function noteServerDate(res: Response) {
  const at = Date.parse(res.headers.get("date") ?? "");
  if (!Number.isNaN(at)) skew = at - Date.now();
}
/** When a request last carried the input to the server (client clock), or 0: the activity ping's throttle. */
let reportedAt = 0;
export const lastReported = () => reportedAt;
/** The header for authenticated requests; none before the first input (a missing header never advances activity). */
export function interactionHeaders(): Record<string, string> {
  if (lastInteraction === null) return {};
  reportedAt = Date.now();
  return { "x-last-interaction": new Date(lastInteraction.serverTime).toISOString() };
}

/** How long before the access token expires it is renewed: past a hidden tab's throttled timers (up to a minute). */
export const RENEW_LEAD_MS = 2 * 60_000;
/**
 * Milliseconds from `now` (client clock) until the token expiring at `expSec` (server clock) is renewed, `lead` before
 * its expiry; null when it lives no longer than that (a family near its absolute cap, where renewing gains nothing:
 * the next request refreshes as before).
 */
export function renewDelay(expSec: number | undefined, now: number, skewMs: number, lead = RENEW_LEAD_MS): number | null {
  if (expSec === undefined) return null;
  const left = expSec * 1000 - skewMs - now;
  return left > lead ? left - lead : null;
}
/**
 * A timer's wait from now until `lead` before `atSec`, an instant on the server's clock (a PC clock minutes fast or weeks
 * slow would otherwise fire at once, in a loop); null when that is already past.
 */
export function serverDelay(atSec: number | undefined, lead: number): number | null {
  const delay = renewDelay(atSec, Date.now(), skew, lead);
  return delay === null ? null : Math.min(delay, MAX_TIMER_MS);
}
