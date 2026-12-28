import { type KeyboardEvent, type ReactNode, lazy, Suspense, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { KeyRound } from "lucide-react";
import { ApiError, bootstrapCodeExpiresAt, lastSignInId, lastSignInProfile, loginWithPasskey, logout, OTP_LENGTH, redeemOtp, session } from "@console/api";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { signInError } from "../lib/refusal";
import { Banner } from "../ui/banner/banner";
import { Button, Form } from "../ui/button/button";
import { Field, TextInput } from "../ui/field/field";
import { SignInPattern } from "../ui/patterns/sign-in";
import { announce } from "../lib/react/announce";
import { ownerReplaced } from "../lib/react/draft-owner";
import { consentDestination, rememberInterrupted } from "../lib/react/session";
import { IDLE_EXPIRED } from "./idle";
import { OtherBrowser } from "./other-browser";
import { usePasskeyObstacle } from "./passkey-obstacle";
import { PublicLinks } from "./public-links";
import { normalizeOtp, readHashOtp } from "./sign-in-code";
import { rememberDomain, rememberedDomains, resumeAutofill } from "./sign-in-id";
import { parseSignInId } from "./sign-in-id-input";
import { useAutofill } from "./use-autofill";
import { chunk, localChunk } from "../lib/chunk-guard";
import { shutOut } from "./session-recovery";

// The reader of the status file shares its chunk with the event client: signing in neither waits for it nor fails with it.
const UnansweredSignIn = lazy(() => localChunk(import("../shell/console/outage-notice")).then((m) => ({ default: m.UnansweredSignIn }), () => ({ default: ({ children }: { children: ReactNode }) => children })));
const RecoveryLoginBody = lazy(() => chunk(import("./LoginRecovery")).then((m) => ({ default: m.RecoveryLoginBody })));

export { SetupPasskey } from "./SetupPasskey";

const loginRoute = getRouteApi("/login");

/** Where to turn after a failed sign-in: a rejected code, or no passkey on this device. */
type Recovery = "code" | "passkey" | null;
// An expired code has its own whole sentence.
const codeRecovery = (e: unknown): Recovery => (e instanceof ApiError && e.status === 401 && e.code !== "code_expired" && !datedCode(e) ? "code" : null);
/** The right code on the wrong day: used before, so that whoever holds the slip notices somebody else's sign-in, or its first day is still ahead. */
const datedCode = (e: unknown) => {
  if (!(e instanceof ApiError)) return null;
  const { used_at: used, starts_at: starts } = e.details;
  if (e.code === "code_used" && typeof used === "string") return t("auth.login.codeUsed", { at: fmtDateTime(used) });
  return e.code === "code_not_started" && typeof starts === "string" ? t("auth.login.codeNotStarted", { at: fmtDate(starts) }) : null;
};
const passkeyRecovery = (e: unknown): Recovery => (signInError(e) === null ? "passkey" : null);
/** The server did not answer, which is not the person's doing. */
const unanswered = (e: unknown) => (e instanceof ApiError ? e.status >= 500 : e instanceof TypeError);

const needsBirthDate = (e: unknown) => e instanceof ApiError && e.code === "birth_date_required";
/** YYMMDD; a year written in full is taken too. */
const BIRTH_LENGTH = 6;
const FULL_YEAR = 8;

export function Login() {
  const nav = useNavigate();
  const { enrolled, cancelled, code, next } = loginRoute.useSearch();
  const obstacle = usePasskeyObstacle();
  // Before the code of an invite link leaves the address bar.
  const [address, setAddress] = useState(() => (typeof window === "undefined" ? "" : window.location.href));
  const codeInput = useRef<HTMLInputElement>(null);
  const codeBox = useRef<HTMLDetailsElement>(null);
  useEffect(() => { if (code) codeInput.current?.focus(); }, [code]);
  const [hashOtp, setHashOtp] = useState(() => readHashOtp());
  const [otp, setOtp] = useState(() => hashOtp?.otp ?? "");
  // The birth date beside a code that asks it: known from the link, or from the server's answer to a typed code.
  const birthInput = useRef<HTMLInputElement>(null);
  const [birthAsked, setBirthAsked] = useState(hashOtp?.birth ?? false);
  const [birth, setBirth] = useState("");
  useEffect(() => { if (birthAsked) birthInput.current?.focus(); }, [birthAsked]);
  const codeFromHash = Boolean(hashOtp);
  const [id, setId] = useState("");
  const [idError, setIdError] = useState<string | null>(null);
  const [pick, setPick] = useState<{ login: string; domains: string[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    // The link of a slip opened over this page changes the address only, and nothing loads anew.
    const read = () => {
      const found = readHashOtp();
      if (!found) return;
      setAddress(window.location.href);
      setHashOtp(found);
      setOtp(found.otp);
      setBirthAsked(found.birth);
      setBirth("");
      setError(null);
      window.history.replaceState(null, "", `${window.location.pathname}${window.location.search}`);
      ((found.birth && birthInput.current) || codeInput.current)?.focus();
    };
    read();
    window.addEventListener("hashchange", read);
    return () => window.removeEventListener("hashchange", read);
  }, []);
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
  // A session that ended for inactivity, or because the account or its company was shut, lands here: say why.
  const ended = useSyncExternalStore(session.subscribe, () => session.ended);
  const why = ended === IDLE_EXPIRED ? "auth.login.idle" : shutOut(ended);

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
    if (next) rememberInterrupted(ownerReplaced() ? next.replace(/[?#].*/s, "") : next);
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
      setError(datedCode(e) ?? signInError(e));
      setDown(unanswered(e));
      setRecovery(onFail(e));
    } finally {
      announce("");
      setBusy(false);
    }
  };
  const codeReady = otp.trim() !== "" && (!birthAsked || birth.length === BIRTH_LENGTH || birth.length === FULL_YEAR);
  const submitOtp = () => {
    if (codeReady) void run(() => redeemOtp(otp, birthAsked ? birth.slice(-BIRTH_LENGTH) : undefined), codeRecovery, t("auth.login.pending"));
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
    : why ? t(why) : null;
  const failed = error && (
    <Banner tone="danger" live="assertive">
      {error}
      {recovery === "code" && <div>{t(birthAsked ? "auth.login.codeOrBirthRejected" : "auth.login.codeRejected")}</div>}
    </Banner>
  );
  const notices = (
    <>
      {down ? <Suspense fallback={failed}><UnansweredSignIn>{failed}</UnansweredSignIn></Suspense> : failed}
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
            {(p) => <TextInput {...p} readOnly={busy} ref={birthInput} inputMode="numeric" autoComplete="off" value={birth} onChange={(e) => setBirth(e.target.value.replace(/\D/g, "").slice(0, FULL_YEAR))} onKeyDown={enterSubmits} />}
          </Field>
        )}
        <Button type="submit" disabled={busy || !codeReady}>{t("auth.login.submitCode")}</Button>
      </Form>
      {/* Only an administrator has these codes, so nobody else meets them on the way in. */}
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
    </details>
  );

  const help = (
    <>
      <p className="muted">{t("auth.login.help")}</p>
      <PublicLinks status={!down} />
    </>
  );
  // No passkey can be used here, so the card holds only the way out and a code is not used up for nothing.
  if (obstacle === "app" || obstacle === "browser") return <SignInPattern title={t("auth.login.title")} context={t("app.name")} body={notices} foot={help} />;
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
