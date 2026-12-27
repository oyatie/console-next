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
/** The other phone answers within seconds while its owner holds both. */
const LOOK_EVERY_MS = 3000;

/** The code another phone scans or types; the dialog closes by itself once that phone has registered. */
export function FurtherPhone({ code, onClose, onAdded }: { code: components["schemas"]["EnrollHandoffResponse"]; onClose: () => void; onAdded: () => void }) {
  const count = useQuery({ ...passkeysQuery, refetchInterval: LOOK_EVERY_MS }).data?.length;
  const [before] = useState(count);
  const added = before !== undefined && count !== undefined && count > before;
  useEffect(() => { if (added) onAdded(); }, [added, onAdded]);
  return (
    <Dialog open title={t("account.phone.add")} onClose={onClose}>
      <KeyValue items={[
        { key: "qr", label: t("account.phone.scan"), value: <Suspense fallback={<div className="qr-slot" aria-hidden="true" />}><QrCode value={buildInviteUrl(window.location.origin, code.otp)} label={t("common.inviteQrLabel")} /></Suspense> },
        { key: "code", label: t("account.phone.type"), value: <code className="code">{code.otp}</code> },
        { key: "until", label: t("account.phone.until"), value: fmtDateTime(code.expires_at) },
      ]} />
      <ActionBar actions={<Button onClick={onClose}>{t("uiSheet.close")}</Button>} />
    </Dialog>
  );
}
