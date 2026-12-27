// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
// eslint-disable-next-line no-restricted-imports -- Go-live synchronizes the server-confirmed phase before navigation.
import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useRouter } from "@tanstack/react-router";
import { ApiError } from "../api";
import { t } from "@console/i18n";
import { fmtDateTime, fmtNumber } from "@console/i18n/format";
import { chunk } from "../../../lib/chunk-guard";
import { codeText } from "../../../lib/code-text";
import { freshOnOpen } from "../../../lib/query";
import { myAccessQuery } from "../../../reference/authz/api";
import { announce } from "../../../lib/react/announce";
import { MAX_RETRY_AFTER_MS } from "../../../lib/react/query-defaults";
import { meQuery } from "../../account/api";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { queryView } from "../../../lib/react/query-view";
import { Button, Check } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { StatRow } from "../../../ui/key-value/key-value";
import { FormSection } from "../../../ui/patterns/form-section";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { goLive, goLivePreviewQuery, goLiveReceiptQuery, modulesQuery, SETUP_READS, type GoLiveFactsSnapshot } from "../api";
import { Blockers, Warnings } from "./go-live-items";
import { onboardingError } from "../present";
import { GoLiveDetails } from "./go-live-details";
import s from "./go-live.module.css";

const GoLiveConsole = lazy(() => chunk(import("./go-live-console")).then((m) => ({ default: m.GoLiveConsole })));

/**
 * The one-way start of operations (design §5.4, ideal-v2 §4): compact blockers with direct fixes, what to look at, and
 * what becomes governed afterwards; once operating, the receipt separates recorded counts from current configuration.
 */
export function GoLive() {
  // From the press until Home the page stays as confirmed: read again, it would turn into the receipt under the pointer.
  const [leaving, setLeaving] = useState(false);
  const [startedAt, setStartedAt] = useState<string>();
  const q = freshOnOpen(useQuery({ ...goLivePreviewQuery, enabled: !leaving }));
  const receipt = useQuery({ ...goLiveReceiptQuery, enabled: q.data?.phase === "OPERATING" });
  const qc = useQueryClient();
  const nav = useNavigate();
  const router = useRouter();
  const location = useRef(router.state.location);
  const [acknowledgedDigest, setAcknowledgedDigest] = useState<string | null>(null);
  const ack = acknowledgedDigest === q.data?.digest;
  const refreshFailed = q.data?.phase === "SETUP" && queryView(q) === "stale";
  const run = useCommand({
    run: async (_: undefined, key: string) => {
      location.current = router.state.location;
      setLeaving(true);
      const result = await goLive(q.data!.digest, ack, q.data!.line_digests, key).catch((error: unknown) => { setLeaving(false); throw error; });
      // Said at once: the reads that Home waits for can take as long as a request may.
      setStartedAt(result.go_live_at);
      announce(t("setup.golive.done", { at: fmtDateTime(result.go_live_at) }));
      // The command's answer updates the rail before a slower profile refetch can move its entries.
      qc.setQueriesData(meQuery, (meData: Awaited<ReturnType<typeof meQuery.queryFn>> | undefined) => meData?.tenant ? {
        ...meData, tenant: { ...meData.tenant, phase: result.phase, go_live_at: result.go_live_at },
      } : meData);
      // shortcut: readiness uses the retry-after limit, use a command deadline when one is exposed.
      let timeout: ReturnType<typeof setTimeout> | undefined;
      try {
        // Reuse pending reads; a failed readiness refresh must not hold a completed go-live.
        await Promise.race([
          Promise.all([
            qc.refetchQueries(myAccessQuery, { cancelRefetch: false }),
            qc.refetchQueries(modulesQuery, { cancelRefetch: false }),
          ]),
          new Promise<void>(resolve => { timeout = setTimeout(resolve, MAX_RETRY_AFTER_MS); }),
        ]).catch(() => undefined);
      } finally { clearTimeout(timeout); }
      return result;
    },
    invalidates: SETUP_READS,
    onSuccess: () => {
      if (router.state.location === location.current) void nav({ to: "/" });
      else setLeaving(false);
    },
  });
  const changed = run.error instanceof ApiError && run.error.code === "preview_stale"
    ? (Array.isArray(run.error.details.changed_codes) ? run.error.details.changed_codes.filter((c): c is string => typeof c === "string") : []) : [];
  const refreshing = q.isError || q.isFetching || (run.error instanceof ApiError && run.error.code === "preview_stale" && q.dataUpdatedAt <= run.submittedAt);
  const operating = q.data?.phase === "OPERATING";
  // The receipt stands above everything else, so the page opens with it, or with the notice that it cannot be read.
  const opening = operating && queryView(receipt) === "loading";
  const effectiveQ = opening ? { ...q, isPending: true, data: undefined } : refreshFailed ? { ...q, error: null } : q;

  const buildParts = (p: NonNullable<typeof q.data>) => {
    const stats = (f: GoLiveFactsSnapshot) => [
      { key: "entities", label: t("setup.golive.details.legal_entity"), value: fmtNumber(f.entities) },
      { key: "workplaces", label: t("setup.golive.details.workplace"), value: fmtNumber(f.workplaces) },
      { key: "registration-todo", label: t("setup.golive.registrationTodo"), value: fmtNumber((f.staffed_workplaces_without_registration ?? 0) + (f.empty_workplaces_without_registration ?? 0)) },
      { key: "units", label: t("setup.golive.details.units"), value: fmtNumber(f.org_units) },
      { key: "people", label: t("setup.stats.people"), value: fmtNumber(f.employees) },
      { key: "later", label: t("setup.golive.later"), value: fmtNumber(f.employees_starting_later) },
      { key: "writes", label: t("setup.bulk.history"), value: fmtNumber(f.setup_writes) },
    ];
    const governedList = (
      <div className={s.stack}>
        <ul className="steps-plain">{p.becomes_governed.map((code) => {
          const text = codeText(`setup.golive.becomes.${code}`, code);
          return <li key={code}>{operating ? codeText(`setup.receipt.applied.${code}`, text) : text}</li>;
        })}</ul>
      </div>
    );
    const governed = (
      <section aria-labelledby="governed">
        <FormSection>
          <div className={s.body}>
            <h2 id="governed">{t(operating ? "setup.receipt.governed" : "setup.golive.governed")}</h2>
            {governedList}
          </div>
        </FormSection>
      </section>
    );

    if (p.phase === "OPERATING") {
      const receiptNode = (
        <QueryState q={receipt} own={onboardingError}>
          {(record) => (
            <section>
              <FormSection>
                <h2>{t(record.facts_snapshot === null ? "setup.receipt.unrecorded" : record.facts_snapshot_version === 1 ? "setup.receipt.recorded" : "setup.receipt.unsupported")}</h2>
                <div className={s.stack}>
                  <div className={s.receiptHead}>
                    <Chip tone="ok">{t("setup.receipt.started.title")}</Chip>
                    <time dateTime={record.go_live_at}>{fmtDateTime(record.go_live_at)}</time>
                  </div>
                  {record.facts_snapshot !== null && record.facts_snapshot_version === 1 && (
                    <div className={s.statsWrap}><StatRow items={stats(record.facts_snapshot)} /></div>
                  )}
                </div>
              </FormSection>
            </section>
          )}
        </QueryState>
      );
      const detailsNode = (
        <section>
          <FormSection>
            <div className={s.body}>
              <h2>{t("setup.receipt.liveDetails")}</h2>
              <GoLiveDetails p={p} />
            </div>
          </FormSection>
        </section>
      );
      const operatingActions = (
        <>
          <Link to="/org/history" className={buttonClass()}>{t("setup.bulk.history")}</Link>
          <Link to="/" className={buttonClass("primary")}>{t("shell.link.todo")}</Link>
        </>
      );
      return {
        governed,
        receiptNode,
        detailsNode,
        operatingActions,
        consequence: t("setup.receipt.started.detail"),
      };
    }

    const sole = p.warnings.some((w) => w.code === "sole_holder");
    const start = <Button variant="primary" disabled={leaving || run.isPending || refreshing} onClick={() => run.mutate(undefined)}>{t("setup.golive.start")}</Button>;
    const notice = (
      <>
        {refreshFailed && <QueryState q={q} inline own={() => t("setup.golive.refreshFailed")}>{() => null}</QueryState>}
        <CommandError error={run.error} own={onboardingError}>{changed.length > 0 && <ul>{changed.map((code) => <li key={code}>{codeText(`setup.golive.changed.${code}`, codeText(`setup.golive.item.${code}`, t("setup.golive.changed")))}</li>)}</ul>}</CommandError>
      </>
    );
    const consequence = <>{sole && <Check checked={ack} disabled={leaving} onChange={(checked) => setAcknowledgedDigest(checked ? p.digest : null)}>{t("setup.golive.soleHolder")}</Check>}{startedAt
      ? t("setup.golive.done", { at: fmtDateTime(startedAt) }) : <>{t("setup.golive.becomes.setup_undo_becomes_correction")} · {t("setup.golive.oneWay")}</>}</>;
    const setupActions = (
      <>
        <Link to="/" className={buttonClass()}>{t("common.back")}</Link>
        {p.blockers.length > 0 || (sole && !ack) || refreshing ? (
          <DisabledReason
            reason={q.isError ? t("setup.golive.refreshFailed") : refreshing ? t("setup.golive.refreshing") : p.blockers.length > 0 ? t("setup.golive.blocked", { count: p.blockers.length }) : t("setup.golive.ackNeeded")}
            control={(c) => <Button variant="primary" {...c}>{t("setup.golive.start")}</Button>}
          />
        ) : (
          start
        )}
      </>
    );
    const setupDetails = (
      <div className={s.body}>
        <Blockers items={p.blockers} changed={changed} owners={p.owner_accounts} />
        <Warnings items={p.warnings} changed={changed} />
        <GoLiveDetails p={p} changed={changed} />
      </div>
    );
    const setupStats = <div className={s.statsWrap}><StatRow items={stats(p.facts)} /></div>;
    return {
      governed,
      setupStats,
      setupDetails,
      notice,
      consequence,
      setupActions,
    };
  };

  const p = q.data;
  const parts = p ? buildParts(p) : null;
  return (
    <Suspense fallback={<ReadSkeleton layout="form" />}>
      <GoLiveConsole
        q={effectiveQ}
        operating={Boolean(operating)}
        body={
          p && parts ? (
            p.phase === "OPERATING" ? (
              <>
                {parts.receiptNode}
                {parts.detailsNode}
              </>
            ) : (
              <>
                <section>{parts.setupStats}</section>
                <section><FormSection>{parts.setupDetails}</FormSection></section>
              </>
            )
          ) : null
        }
        asideLabel={t(operating ? "setup.receipt.governed" : "setup.golive.governed")}
        aside={parts ? parts.governed : null}
        notice={parts && p?.phase !== "OPERATING" ? parts.notice : undefined}
        consequence={parts ? parts.consequence : null}
        actions={parts ? (p?.phase === "OPERATING" ? parts.operatingActions : parts.setupActions) : null}
      />
    </Suspense>
  );
}
