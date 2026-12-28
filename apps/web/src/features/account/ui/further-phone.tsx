// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { chunk } from "../../../lib/chunk-guard";
import { buildInviteUrl } from "../../../lib/pure/invite-link";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { KeyValue } from "../../../ui/key-value/key-value";
import { passkeysQuery } from "../api";

const QrCode = lazy(() => chunk(import("../../../ui/qr-code/qr-code")));

/** The code another phone scans or types; the dialog closes by itself once that phone has registered. */
export function FurtherPhone({ code, onClose, onAdded }: { code: components["schemas"]["EnrollHandoffResponse"]; onClose: () => void; onAdded: (id: string) => void }) {
  // The open dialog holds back what the event stream tells; this one read follows it.
  const { data: passkeys, isStale, refetch } = useQuery({ ...passkeysQuery, staleTime: Infinity });
  useEffect(() => { if (isStale) void refetch(); }, [isStale, refetch]);
  const [before] = useState(passkeys);
  const added = before && passkeys?.find(p => !before.some(old => old.id === p.id))?.id;
  useEffect(() => { if (added) onAdded(added); }, [added, onAdded]);
  return (
    <Dialog open title={t("accounts.phone.add")} onClose={onClose}>
      <KeyValue items={[
        { key: "qr", label: t("accounts.phone.scan"), value: <Suspense fallback={<div className="qr-slot" aria-hidden="true" />}><QrCode value={buildInviteUrl(window.location.origin, code.otp)} label={t("common.inviteQrLabel")} /></Suspense> },
        { key: "code", label: t("accounts.phone.type"), value: <code className="code">{code.otp}</code> },
        { key: "until", label: t("accounts.phone.until"), value: fmtDateTime(code.expires_at) },
      ]} />
      <p>{t("accounts.phone.private")}</p>
      <ActionBar actions={<Button onClick={onClose}>{t("uiSheet.close")}</Button>} />
    </Dialog>
  );
}
