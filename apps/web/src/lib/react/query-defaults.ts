import { ApiError, isDeadlineTimeout } from "@console/api";

/**
 * A refusal (4xx: not signed in, no permission, not found, refused by a rule) is the server's answer, not a fault:
 * it is shown once and never asked again on its own. Only a person's retry (refetch) asks again.
 */
export const isAnswer = (e: unknown): e is ApiError => e instanceof ApiError && e.status >= 400 && e.status < 500;

/**
 * The app's query defaults for refusals and faults. A fault (5xx, network) is retried twice, after the server's
 * Retry-After when it sent one; a 429 with Retry-After is retried the same way, and a Retry-After longer than
 * MAX_RETRY_AFTER_MS is not waited out (the error says when to come back). A client deadline timeout
 * (isDeadlineTimeout) already spent the server timeout plus transport slack and is not retried automatically.
 * An exhausted read stays failed on mount: the shell's pending gate and a child reading the same key must not
 * restart each other's retry budgets. So a read with no data that fails, is retried by the person (Retry), and is
 * left before that retry lands shows the earlier failure on return; one more Retry recovers, and that is accepted.
 * Nothing re-reads on a timer, on focus or on reconnect: the event stream (lib/live) invalidates.
 */
/** The longest Retry-After a read waits on its own; past it the error shows when to come back (TS-28). */
export const MAX_RETRY_AFTER_MS = 30_000;
/** A 429 or 503 that says when to come back: retried no sooner (RFC 9110 §10.2.3). */
const comeBack = (e: unknown) => e instanceof ApiError && (e.status === 429 || e.status === 503) && e.retryAfterMs !== undefined;
const retryable = (e: unknown) => {
  if (isDeadlineTimeout(e)) return false;
  return comeBack(e) ? (e as ApiError).retryAfterMs! <= MAX_RETRY_AFTER_MS : !isAnswer(e);
};

export const queryDefaults = {
  retry: (n: number, e: unknown) => retryable(e) && n < 2,
  retryDelay: (n: number, e: unknown) => Math.max(e instanceof ApiError ? e.retryAfterMs ?? 0 : 0, Math.min(1000 * 2 ** n * (1 + Math.random()), MAX_RETRY_AFTER_MS)),
  retryOnMount: false,
  refetchOnWindowFocus: false,
  refetchOnReconnect: false,
};
