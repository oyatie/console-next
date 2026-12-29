import { useEffect, useRef } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { OWN_ECHO_MS } from "../freshness";
import { api, ApiError, unwrap } from "@console/api";
import { invalidatePaths, invalidateWhere, landRail, underPath, type PathPrefix } from "../query";
import { announce, watchFocus } from "./announce";
import { focusRefused, pressedNow } from "./focus-refused";

/**
 * 5xx refusals a handler answers before it writes anything (their routes' tests assert nothing written): a shed import
 * apply, an expired import run, an atomic import timeout, an unavailable RRN vault, a number form waiting on an import's
 * recording lock, a write waiting on other work on its payroll month or period, and a bulk setup delete the server failed
 * whole (one transaction). Their outcome is known, so they never hold the intent for a check.
 */
export const REFUSED_BEFORE_WRITE: ReadonlySet<string> = new Set(["import_apply_busy", "import_run_expired", "import_apply_timed_out", "rrn_vault_unavailable", "bank_account_vault_unavailable", "recording_busy", "payroll_busy", "period_busy"]);

/** Uncertain commands retain their identity until their original outcome has been checked. */
export const outcomeUnknown = (error: unknown) => error instanceof TypeError || (error instanceof ApiError && (
  error.status === 0 || (error.status >= 500 && !REFUSED_BEFORE_WRITE.has(error.code)) || error.code === "command_processing" || error.code === "command_applied"
));
/** An authoritative read found no application; an idempotent command may replay its frozen intent. */
export const COMMAND_NOT_APPLIED = Symbol("command_not_applied");
const renewalUnreachable = (error: unknown): error is ApiError => error instanceof ApiError && error.code === "session_renewal_unreachable";
export const keepsKey = outcomeUnknown;

/** Each uncertain failure's recovery (its command's `check`), so the shared refusal can offer it in place. */
const recoveries = new WeakMap<object, () => void>();
/** How to finish an uncertain command where it failed: read its original outcome, then complete it under its key. */
export const recoveryOf = (error: unknown) => (typeof error === "object" && error !== null ? recoveries.get(error) : undefined);

/** Refusals that came once somebody was working in another field: they are announced, and the focus stays there. */
export const focusStays = new WeakSet<object>();

/** Callers that do not yet thread their key still link the actual transport intent when available. */
function commandFailure(error: unknown, requestKey: string): unknown {
  if (error instanceof TypeError) return new ApiError(0, "command_unknown", "", [], undefined, false, [], { requestKey });
  if (!(error instanceof ApiError) || error.requestKey || !outcomeUnknown(error)) return error;
  return new ApiError(error.status, error.code, error.message, error.reasons, error.operationId, error.fromServer, error.refusals, { ...error, requestKey });
}

/**
 * Whether `error` says the server has moved on from what this screen read (409: a stale revision, a record changed
 * or removed meanwhile). The command's reads are then refreshed, so the next attempt starts from the newest state
 * instead of being refused again on the same stale read. An erased customer answers 404 and is as stale.
 */
export const readsAreStale = (error: unknown) => error instanceof ApiError && (error.status === 409 || error.code === "tenant_erased");

/**
 * A server command. One idempotency key per user intent; an uncertain result stays pending until
 * the original outcome is checked. Ordinary refusals and local cancellations allow a new intent.
 * `error` is whatever failed (ApiError or a network fault); render it with <CommandError>.
 */
export function useCommand<I, O>(opts: {
  run: (input: I, idempotencyKey: string) => Promise<O>;
  /** Reads the original outcome without sending the command again; a failed read keeps the intent blocked. */
  verify?: (input: I, idempotencyKey: string) => Promise<O | typeof COMMAND_NOT_APPLIED>;
  /** API path prefixes whose reads this command may change (lib/query.ts). */
  invalidates?: readonly PathPrefix[];
  /**
   * Hold `onSuccess` (the command stays pending) until the open reads under `invalidates` have re-read, so the
   * result and what it changed land in one frame instead of the page shifting under the next click. A function decides
   * by the answer: one that says nothing was written waits for no read, the menu's included.
   */
  settle?: boolean | ((out: O) => boolean);
  /**
   * Stay pending until the first of `invalidates` has been read again, so the result and the redrawn view land in
   * one frame (a chart that relayouts after its receipt moves what the user is about to press).
   */
  awaitFirstRead?: boolean;
  onSuccess?: (out: O, input: I) => void;
  /** The failure, also when it arrives after the screen that sent the command is gone. */
  onFailure?: (error: unknown) => void;
  /** The server-confirmed result, announced to assistive tech (polite live region). */
  announce?: (out: O, input: I) => string;
  /** One-time secrets: the result is dropped from memory (state and cache) once handed to onSuccess. */
  forget?: boolean;
}) {
  const qc = useQueryClient();
  const key = useRef<string | null>(null);
  const checking = useRef<unknown>(undefined);
  const intent = useRef<{ input: I; run: () => Promise<O> } | null>(null);
  const recovery = useRef<(() => Promise<O>) | null>(null);
  // Live state for `check`, which a failure keeps for later (render values would be stale by then).
  const sending = useRef(false);
  const failed = useRef<unknown>(undefined);
  const pressed = useRef<HTMLElement | null>(null);
  const m = useMutation({
    mutationFn: async (input: I) => {
      const recover = recovery.current;
      recovery.current = null;
      if (checking.current !== undefined && !recover) throw checking.current;
      const requestKey = (key.current ??= crypto.randomUUID());
      if (!recover) intent.current = { input, run: () => opts.run(input, requestKey) };
      try {
        return await (recover ? recover() : intent.current!.run());
      } catch (error) {
        throw commandFailure(error, requestKey);
      }
    },
    gcTime: opts.forget ? 0 : undefined,
    // The live stream tells this command's own echo from somebody else's change by it (lib/live).
    meta: { invalidates: opts.invalidates ?? [] },
    onMutate: () => {
      sending.current = true;
      // Asking for the outcome is pressed on the notice, which goes: the refusal then returns to the form's own button.
      if (!recovery.current) pressed.current = pressedNow();
      return watchFocus();
    },
    onSettled: (_out, error) => {
      sending.current = false;
      failed.current = error ?? undefined;
    },
    onSuccess: async (out, input, answered) => {
      key.current = null;
      checking.current = undefined;
      const reads = invalidatePaths(qc, opts.invalidates ?? []);
      const rail = landRail(qc, opts.invalidates ?? []);
      const settle = typeof opts.settle === "function" ? opts.settle(out) : opts.settle;
      if (settle) await Promise.all(reads);
      else if (opts.awaitFirstRead) await reads[0]?.catch(() => undefined);
      if (settle !== false) await rail;
      answered(() => opts.onSuccess?.(out, input));
      if (opts.announce) announce(opts.announce(out, input));
    },
    onError: (error, _input, answered) => {
      answered?.(wentOn => {
        if (wentOn) focusStays.add(error);
        else if (pressed.current) focusRefused(pressed.current);
      });
      if (keepsKey(error)) {
        checking.current = error;
        if (error instanceof ApiError && error.requestKey) key.current = error.requestKey;
        if (typeof error === "object" && error !== null) recoveries.set(error, () => check());
      } else {
        // A 401 never records an outcome: keep its key, but allow the form's current input.
        key.current = renewalUnreachable(error) ? error.requestKey ?? key.current : null;
        checking.current = undefined;
      }
      opts.onFailure?.(error);
      if (readsAreStale(error)) void invalidateWhere(qc, path => (opts.invalidates ?? []).some(prefix => underPath(prefix)([path])));
    },
  });
  // The hook-level onSuccess runs before the success state lands, so the reset waits for it.
  const { isSuccess, reset } = m;
  useEffect(() => {
    if (opts.forget && isSuccess) reset();
  }, [opts.forget, isSuccess, reset]);
  /** Explicit recovery: check the outcome before replaying the frozen request under its original key. */
  const check = (read?: (requestKey: string) => Promise<O | typeof COMMAND_NOT_APPLIED>) => {
    if ((checking.current === undefined && !read && !(failed.current !== undefined && opts.verify)) || !intent.current || sending.current || recovery.current) return;
    const original = intent.current;
    const requestKey = key.current!;
    // A refused lookup does not resolve the original command; the answer that it has ended does.
    const readFailure = (error: unknown) => error instanceof ApiError && error.code === "command_settled" ? error : checking.current ?? failed.current ?? error;
    const readOutcome = read ?? (opts.verify ? (k: string) => opts.verify!(original.input, k) : undefined);
    recovery.current = readOutcome ? async () => {
      let result: O | typeof COMMAND_NOT_APPLIED;
      try { result = await readOutcome(requestKey); } catch (error) { throw readFailure(error); }
      return result === COMMAND_NOT_APPLIED ? original.run() : result as O;
    } : async () => {
      const out = await unwrap(api.GET("/api/v1/requests/{key}", { params: { path: { key: requestKey } } })).catch((error) => {
        if (error instanceof ApiError && error.status === 404 && error.code === "request_not_found") return null;
        throw readFailure(error);
      });
      if (out && (out.masked || !["APPLIED", "PROCESSING"].includes(out.state))) throw new ApiError(409, "command_settled", "", [], out.id);
      return original.run();
    };
    m.mutate(original.input);
  };
  return {
    ...m,
    isSending: m.isPending,
    /** Whether a press is under way already, told before the next render shows it. */
    underWay: () => sending.current,
    isChecking: outcomeUnknown(m.error),
    isPending: m.isPending || outcomeUnknown(m.error),
    requestKey: m.error instanceof ApiError ? m.error.requestKey : undefined,
    check,
    mutate: (...args: Parameters<typeof m.mutate>) => {
      if (checking.current === undefined) m.mutate(...args);
    },
    mutateAsync: (...args: Parameters<typeof m.mutateAsync>) => checking.current === undefined
      ? m.mutateAsync(...args) : Promise.reject(checking.current),
    reset: () => {
      if (checking.current !== undefined) return;
      failed.current = undefined;
      reset();
    },
  };
}

/**
 * Whether this tab is sending a command or sent one within the echo window: a read that lands then answers the user's
 * own act (a screen may move on with it), where one landing at any other time is someone else's change.
 */
export function useOwnWrite() {
  const qc = useQueryClient();
  return () => qc.getMutationCache().getAll().some((m) => m.state.status === "pending" || Date.now() - m.state.submittedAt < OWN_ECHO_MS);
}
