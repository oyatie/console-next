import { type KeyboardEvent, lazy, Suspense, useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { KeyRound } from "lucide-react";
import { passkeysSupported } from "@console/api/web";
import { ApiError, bootstrapCodeExpiresAt, lastSignInId, lastSignInProfile, loginWithPasskey, logout, passkeyAutofill, redeemOtp, session } from "@console/api";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { OTP_LENGTH, OTP_GROUP_LENGTH } from "@console/api";
export { OTP_LENGTH } from "@console/api";
import { signInError } from "../lib/refusal";
import { Banner } from "../ui/banner/banner";
import { Button, Form } from "../ui/button/button";
import { Field, TextInput } from "../ui/field/field";
import { SignInPattern } from "../ui/patterns/sign-in";
import { announce } from "../lib/react/announce";
import { consentDestination, rememberInterrupted } from "../lib/react/session";
import { UnansweredSignIn } from "../shell/console/outage-notice";
import { IDLE_EXPIRED } from "./idle";
import { OtherBrowser } from "./other-browser";
import { usePasskeyObstacle } from "./passkey-obstacle";
import { SignInHelp } from "./sign-in-help";
import { autofillPaused, rememberDomain, rememberedDomains, resumeAutofill } from "./sign-in-id";
import { parseSignInId } from "./sign-in-id-input";
import { chunk } from "../lib/chunk-guard";

const RecoveryLoginBody = lazy(() => chunk(import("./LoginRecovery")).then((m) => ({ default: m.RecoveryLoginBody })));

export { SetupPasskey } from "./SetupPasskey";

const loginRoute = getRouteApi("/login");

/** Canonicalize 10-char Crockford OTPs (which hold no O, I or L: read as the digits they look like); keep case-sensitive `cop_` operator tokens and legacy short codes intact. */
export const normalizeOtp = (text: string) => {
  const raw = text.replace(/\s/g, "");
  if (raw.startsWith("cop_")) return raw;
  const symbols = raw.replaceAll("-", "");
  if (symbols.length < OTP_LENGTH) return raw;
  const folded = symbols.toUpperCase().slice(0, OTP_LENGTH).replaceAll("O", "0").replace(/[IL]/g, "1");
  return `${folded.slice(0, OTP_GROUP_LENGTH)}-${folded.slice(OTP_GROUP_LENGTH)}`;
};

/** Where to turn after a failed sign-in: a rejected code, or no passkey on this device. */
type Recovery = "code" | "passkey" | null;
const codeRecovery = (e: unknown): Recovery => (e instanceof ApiError && e.status === 401 ? "code" : null);
const passkeyRecovery = (e: unknown): Recovery => (signInError(e) === null ? "passkey" : null);
/** The server did not answer, which is not the person's doing. */
const unanswered = (e: unknown) => (e instanceof ApiError ? e.status >= 500 : e instanceof TypeError);

/**
 * The browser's passkey autofill on the sign-in ID field (LS-C38, decisions #33): one conditional request from mount,
 * renewed before its ceremony expires, aborted before any modal ceremony (a pending one makes the next fail). Not
 * started after a sign-out or a failed sign-in in this tab (auth/sign-in-id.ts) until the next sign-in.
 */
function useAutofill(signedIn: () => Promise<void>, setBusy: (busy: boolean) => void) {
  const pending = useRef<AbortController | null>(null);
  // Set once a modal ceremony starts or the screen leaves: a start still awaiting the feature check then stays out.
  const stopped = useRef(false);
  const cancel = () => {
    pending.current?.abort();
    pending.current = null;
  };
  const start = useRef(async () => {
    if (pending.current || !(await passkeyAutofill()) || stopped.current || pending.current) return;
    const ctl = (pending.current = new AbortController());
    let renew: ReturnType<typeof setTimeout> | undefined;
    const onStart = (renewIn: number | null) => {
      if (renewIn !== null) renew = setTimeout(() => (cancel(), void start.current()), renewIn);
    };
    let asserted = false;
    const onAsserted = () => {
      asserted = true;
      clearTimeout(renew);
      setBusy(true);
    };
    try {
      await loginWithPasskey({ mediation: "conditional", signal: ctl.signal, onStart, onAsserted });
      await signedIn();
    } catch (e) {
      void e;
      // Conditional autofill is passive: failures are never displayed as error banners (issue #44).
    } finally {
      clearTimeout(renew);
      if (asserted) setBusy(false);
      if (pending.current === ctl) pending.current = null;
    }
  });
  const stop = useCallback(() => {
    stopped.current = true;
    pending.current?.abort();
    pending.current = null;
  }, []);
  useEffect(() => {
    stopped.current = false;
    if (!autofillPaused()) void start.current();
    return stop;
  }, [stop]);
  return stop;
}

/** The code of an invite link, and whether it also asks the birth date. */
function readHashOtp(): { otp: string; birth: boolean } | null {
  if (typeof window === "undefined") return null;
  const hash = window.location.hash;
  if (!hash || hash.length <= 1) return null;
  const params = new URLSearchParams(hash.slice(1));
  const fragOtp = params.get("otp")?.trim();
  return fragOtp ? { otp: normalizeOtp(fragOtp), birth: params.has("birth") } : null;
}
const needsBirthDate = (e: unknown) => e instanceof ApiError && e.code === "birth_date_required";
const BIRTH_LENGTH = 6;

export function Login() {
  const nav = useNavigate();
  const { enrolled, cancelled, code, next } = loginRoute.useSearch();
  const obstacle = usePasskeyObstacle();
  // Before the code of an invite link leaves the address bar.
  const [address] = useState(() => (typeof window === "undefined" ? "" : window.location.href));
  const codeInput = useRef<HTMLInputElement>(null);
  const codeBox = useRef<HTMLDetailsElement>(null);
  useEffect(() => { if (code) codeInput.current?.focus(); }, [code]);
  const [initialHashOtp] = useState(() => readHashOtp());
  const [otp, setOtp] = useState(() => initialHashOtp?.otp ?? "");
  // The birth date beside a code that asks it: known from the link, or from the server's answer to a typed code.
  const birthInput = useRef<HTMLInputElement>(null);
  const [birthAsked, setBirthAsked] = useState(initialHashOtp?.birth ?? false);
  const [birth, setBirth] = useState("");
  useEffect(() => { if (birthAsked) birthInput.current?.focus(); }, [birthAsked]);
  const codeFromHash = Boolean(initialHashOtp);
  useEffect(() => {
    if (!initialHashOtp || typeof window === "undefined") return;
    window.history.replaceState(null, "", `${window.location.pathname}${window.location.search}`);
    (birthInput.current ?? codeInput.current)?.focus();
  }, [initialHashOtp]);
  const [id, setId] = useState("");
  const [idError, setIdError] = useState<string | null>(null);
  const [pick, setPick] = useState<{ login: string; domains: string[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [down, setDown] = useState(false);
  const [busy, setBusy] = useState(false);
  const [recovery, setRecovery] = useState<Recovery>(null);
  const [recoveryOpen, setRecoveryOpen] = useState(false);
  // No passkey here: somebody signing in for the first time finds the box for their code open, with the message that names it.
  useEffect(() => {
    if (recovery !== "passkey" || !codeBox.current) return;
    codeBox.current.open = true;
    codeInput.current?.focus();
  }, [recovery]);
  // A reload (or a new tab) after the server ended the session for inactivity lands here: say why.
  const idle = useSyncExternalStore(session.subscribe, () => session.ended === IDLE_EXPIRED);

  const signedIn = async () => {
    // A code redeemed by someone who already has a passkey, for example: this session can go nowhere.
    if (session.stage === "stale") {
      await logout();
      setError(t("auth.login.stale"));
      return;
    }
    const submittedDomain = lastSignInId()?.split("@")[1];
    const profile = lastSignInProfile();
    if (!profile || profile.user_id === session.claims?.sub) {
      const currentDomain = profile?.name.split("@")[1] ?? submittedDomain;
      if (currentDomain) rememberDomain(currentDomain, submittedDomain);
    }
    resumeAutofill();
    if (next) rememberInterrupted(next);
    await nav({ href: session.stage === "enroll" ? "/setup-passkey" : consentDestination() });
  };
  const abortAutofill = useAutofill(signedIn, setBusy);
  const run = async (fn: () => Promise<void>, onFail: (e: unknown) => Recovery, pending?: string) => {
    abortAutofill();
    setBusy(true);
    setError(null);
    setDown(false);
    setRecovery(null);
    announce(pending ?? "");
    try {
      await fn();
      await signedIn();
    } catch (e) {
      // The next step of a good code, not an error.
      if (needsBirthDate(e)) return setBirthAsked(true);
      setError(signInError(e));
      setDown(unanswered(e));
      setRecovery(onFail(e));
    } finally {
      announce("");
      setBusy(false);
    }
  };
  const codeReady = otp.trim() !== "" && (!birthAsked || birth.length === BIRTH_LENGTH);
  const submitOtp = () => {
    if (codeReady) void run(() => redeemOtp(otp, birthAsked ? birth : undefined), codeRecovery, t("auth.login.pending"));
  };
  const enterSubmits = (e: KeyboardEvent) => void (e.key === "Enter" && !(e.nativeEvent.isComposing || e.keyCode === 229) && !busy && submitOtp());
  // Identifier first: the challenge names this account's passkeys, so a security key with no resident slot works.
  const signInAs = (identifier: string) => run(() => loginWithPasskey({ identifier }), passkeyRecovery);
  const submitId = () => {
    const parsed = parseSignInId(id, rememberedDomains());
    setPick(parsed.kind === "pick" ? parsed : null);
    setIdError(
      parsed.kind === "invalid" ? t(parsed.nonAscii ? "auth.login.id.nonAscii" : "auth.login.id.invalid") : parsed.kind === "needDomain" ? t("auth.login.id.needDomain") : null,
    );
    if (parsed.kind === "ok") void signInAs(parsed.id);
  };

  const isOperatorInvite = otp.startsWith("cop_");
  const registered = bootstrapCodeExpiresAt();
  const notice = obstacle ? t(obstacle === "browser" ? "auth.passkey.unavailable" : `auth.login.obstacle.${obstacle}`)
    : error ? null
    // No usable passkey here: one message for every account state (no enumeration), naming every way on.
    : recovery === "passkey" ? t("auth.login.noPasskey")
    // Next steps, not errors: the passkey is registered and only the automatic sign-in after enrollment failed, or the
    // server ended the last session for inactivity.
    : cancelled ? (registered ? t("auth.login.cancelled", { at: fmtDateTime(registered) }) : t("auth.login.cancelledUnknown"))
    : enrolled ? t("auth.login.enrolled")
    : idle ? t("auth.login.idle") : null;
  const failed = error && (
    <Banner tone="danger" live="assertive">
      {error}
      {recovery === "code" && <div>{t(birthAsked ? "auth.login.codeOrBirthRejected" : "auth.login.codeRejected")}</div>}
    </Banner>
  );
  const notices = (
    <>
      {down ? <UnansweredSignIn>{failed}</UnansweredSignIn> : failed}
      {notice && <Banner live="polite" tone={obstacle ? "warn" : "info"} actions={obstacle && obstacle !== "lock" && <OtherBrowser address={address} />}>{notice}</Banner>}
    </>
  );
  const body = (
    <>
      <Form className="form" onSubmit={submitId}>
        <Field label={t("auth.login.id")} required={null} hint={t("auth.login.idHint")} error={idError ?? undefined}>
          {/* `username webauthn`: the browser offers the passkey from this field's autofill. */}
          {(p) => (
            <TextInput
              {...p}
              readOnly={busy}
              autoComplete="username webauthn"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              inputMode="email"
              value={id}
              onChange={(e) => (setId(e.target.value), setIdError(null), setPick(null))}
            />
          )}
        </Field>
        {pick && (
          <div className="row" role="group" aria-label={t("auth.login.id.pick")}>
            {pick.domains
              .map((d) => ({ d, full: [pick.login, d].join("@") }))
              .map(({ d, full }) => (
                <Button key={d} disabled={busy} onClick={() => void signInAs(full)}>
                  {full}
                </Button>
              ))}
          </div>
        )}
        <Button type="submit" variant="primary" disabled={busy}>{t("auth.login.continue")}</Button>
      </Form>
      <Button disabled={busy} onClick={() => run(() => loginWithPasskey(), passkeyRecovery)}>
        <KeyRound size={16} aria-hidden /> {t("auth.login.passkey")}
      </Button>
    </>
  );
  const showCodeDisclosure = Boolean(code || codeFromHash);
  const secondary = (
    <>
      <details ref={codeBox} open={showCodeDisclosure || undefined}>
        <summary>{t(showCodeDisclosure ? "auth.login.code" : "auth.login.or")}</summary>
        <Form className="form" data-code-summary={showCodeDisclosure || undefined} onSubmit={submitOtp}>
          <Field label={t("auth.login.code")} required={null} hint={isOperatorInvite ? undefined : t("auth.login.codeHint", { count: otp.replaceAll("-", "").length, length: OTP_LENGTH })}>
            {/* Enter submits only this code form; the server also accepts outstanding legacy codes. */}
            {(p) => (
              <TextInput
                {...p}
                aria-label={t("auth.login.code")}
                readOnly={busy}
                className="code"
                ref={codeInput}
                autoComplete="one-time-code"
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
                value={otp}
                onChange={(e) => setOtp(normalizeOtp(e.target.value))}
                onKeyDown={enterSubmits}
              />
            )}
          </Field>
          {birthAsked && (
            <Field label={t("auth.login.birth")} required={null}>
              {(p) => <TextInput {...p} readOnly={busy} ref={birthInput} inputMode="numeric" autoComplete="off" maxLength={BIRTH_LENGTH} value={birth} onChange={(e) => setBirth(e.target.value.replace(/\D/g, ""))} onKeyDown={enterSubmits} />}
            </Field>
          )}
          <Button type="submit" disabled={busy || !codeReady}>{t("auth.login.submitCode")}</Button>
        </Form>
      </details>
      <details onToggle={(e) => e.currentTarget.open && setRecoveryOpen(true)}>
        <summary>{t("auth.recovery.open")}</summary>
        {recoveryOpen && (
          <Suspense fallback={null}>
            <RecoveryLoginBody
              defaultId={id}
              busy={busy}
              setBusy={setBusy}
              abortAutofill={abortAutofill}
              onError={setError}
              normalizeCode={normalizeOtp}
              runRedeem={(fn) => void run(fn, codeRecovery, t("auth.login.pending"))}
            />
          </Suspense>
        )}
      </details>
    </>
  );

  const help = <SignInHelp defaultId={id} />;
  // Nothing can sign in here, so the card holds only the way out and a code is not used up for nothing.
  if (obstacle && !passkeysSupported()) return <SignInPattern title={t("auth.login.title")} context={t("app.name")} body={notices} foot={help} />;
  return (
    <SignInPattern
      title={t("auth.login.title")}
      context={t("app.name")}
      busy={busy}
      notices={notices}
      body={body}
      secondary={secondary}
      foot={help}
    />
  );
}
