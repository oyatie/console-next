// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { KeyRound, LogOut } from "lucide-react";
import {
  ApiError,
  acceptConsent,
  consentDocuments,
  logout,
  PASSKEY_ENROLLED,
  registerPasskey,
  session,
} from "@console/api";
import { t } from "@console/i18n";
import { chunk } from "../lib/chunk-guard";
import { freshOnOpen, read } from "../lib/query";
import { consentDestination } from "../lib/react/session";
import { signInError } from "../lib/refusal";
import { Banner } from "../ui/banner/banner";
import { Button } from "../ui/button/button";
import { Card } from "../ui/card/card";
import { Checks } from "../ui/choice/checks";
import { PageHead } from "../ui/page-head/page-head";
import { SignInPattern } from "../ui/patterns/sign-in";
import { Skeleton } from "../ui/skeleton/skeleton";
import { pauseAutofill, rememberDomain } from "./sign-in-id";

// An operator's recovery card sits above the commit buttons: its chunk and its status are in before the card shows,
// or their late arrival pushes the buttons from under a press.
const recoveryCard = () =>
  Promise.all([chunk(import("./SetupPasskeyRecovery")), chunk(import("@console/api/recovery"))]).then(async ([card, { recoveryStatus }]) => ({
    Card: card.SetupPasskeyRecovery,
    // A failed read leaves the card hidden, as it did.
    status: await recoveryStatus().catch(() => undefined),
  }));

export function SetupPasskey() {
  const nav = useNavigate();
  const privacyDescription = useId();
  const policyLine = useId();
  const termsDescription = useId();
  const disabledDescription = useId();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [signoffs, setSignoffs] = useState<string[]>([]);
  const documents = freshOnOpen(useQuery({ ...read("/api/v1/onboarding/terms", consentDocuments), retry: false, staleTime: 0, refetchOnMount: "always", refetchOnWindowFocus: false, refetchOnReconnect: false }));
  const isAppSession = session.stage === "app";
  const failed = documents.isError;
  const unpublished = documents.error instanceof ApiError && documents.error.status === 409 && documents.error.code === "terms_not_published";
  const loading = documents.isPending || documents.isFetching;
  const ready = documents.data && !failed && !loading;
  const accepted = session.consentAccepted;
  const confirmed = accepted || (signoffs.includes("privacy") && signoffs.includes("terms"));
  // Kept under the status it carries: invalidating that status reloads the card with it.
  const recovery = useQuery({ ...read("/api/v1/auth/recovery/status", recoveryCard, "card"), enabled: !isAppSession, retry: false, throwOnError: true });
  const Recovery = recovery.data?.Card;
  const held = (loading && !documents.data) || (!isAppSession && recovery.isPending);

  const enroll = async () => {
    if (!ready || !confirmed || busy) return;
    setBusy(true);
    setError(null);
    try {
      if (!accepted) await acceptConsent(documents.data);
      if (!isAppSession) {
        const signInId = await registerPasskey();
        if (signInId) rememberDomain(signInId.split("@")[1]!);
      }
      await nav({ href: consentDestination() });
    } catch (e) {
      if (e instanceof Error && e.message === PASSKEY_ENROLLED) {
        pauseAutofill();
        return void (await nav({ to: "/login", search: { enrolled: true } }));
      }
      setError(signInError(e));
    } finally {
      setBusy(false);
    }
  };
  const retry = () => {
    setSignoffs([]);
    void documents.refetch();
  };

  const title = t(isAppSession ? "auth.setup.consent.title" : "auth.setup.title");
  const loadingSkeleton = <Skeleton bones={["title", "row", "row"]} label={t("common.loading")} />;
  const notices = (
    <>
      {error && <Banner tone="danger" live="assertive">{error}</Banner>}
      {loading && <Skeleton bones={["row", "row"]} label={t("common.loading")} />}
      {failed && <Banner tone="danger" live="assertive">
        {t(unpublished ? "setup.error.terms_not_published" : "auth.setup.consent.loadFailed")}
        <Button disabled={busy || loading} onClick={retry}>{t("common.retry")}</Button>
      </Banner>}
    </>
  );

  const consentBody = (
    <>
      <div className="form">
        <Checks
          label={t("auth.setup.consent.title")}
          items={[
            { id: "privacy", label: t("auth.setup.consent.privacy"), description: `${policyLine} ${privacyDescription}` },
            { id: "terms", label: t("auth.setup.consent.terms"), description: termsDescription },
          ]}
          value={accepted ? ["privacy", "terms"] : signoffs}
          onChange={setSignoffs}
          isDisabled={busy || !ready}
        />
        {documents.data && <>
          <div className="muted auth__terms" id={policyLine}>{t("auth.setup.consent.policy")}: {documents.data.privacy.policy_url}</div>
          <details className="muted" id={privacyDescription}>
            <summary>{t("auth.setup.consent.privacy")} · {t("auth.setup.consent.disclosure")}{documents.data.privacy.review_pending && <> ({t("auth.setup.consent.reviewPending")})</>}</summary>
            <p className="auth__terms">{documents.data.privacy.body}</p>
          </details>
          <details className="muted" id={termsDescription}>
            <summary>{t("auth.setup.consent.terms")} · {t("auth.setup.consent.disclosure")}</summary>
            <p className="auth__terms">{documents.data.body}</p>
          </details>
        </>}
      </div>
      {Recovery && <Recovery status={recovery.data?.status} consented={confirmed} busy={busy} setBusy={setBusy} onError={setError} />}
      <Button variant="primary" disabled={busy || !ready || !confirmed} aria-describedby={!confirmed ? disabledDescription : undefined} onClick={enroll}>
        {!isAppSession && <KeyRound size={16} aria-hidden />} {t(isAppSession ? "auth.setup.consent.continue" : "auth.setup.register")}
      </Button>
      {!confirmed && <p className="muted" id={disabledDescription}>{t("auth.setup.consent.required")}</p>}
    </>
  );
  const foot = (
    <Button variant="ghost" disabled={busy} onClick={() => void logout().then(() => nav({ to: "/login", search: isAppSession || unpublished ? {} : { cancelled: 1 } }))}>
      <LogOut size={16} aria-hidden /> {t(isAppSession || unpublished ? "shell.logout" : "auth.setup.cancel")}
    </Button>
  );

  return (
    <SignInPattern
      title={title}
      context={t("app.name")}
      busy={busy}
      loading={held ? loadingSkeleton : undefined}
      notices={notices}
      body={consentBody}
      foot={foot}
      baseline={() => (
        <main className="auth">
          {held ? loadingSkeleton : <div className="auth__frame"><Card flush><div className="auth__content" aria-busy={busy || undefined}>
            <PageHead title={title} />
            {notices}
            {consentBody}
            {foot}
          </div></Card></div>}
        </main>
      )}
    />
  );
}
