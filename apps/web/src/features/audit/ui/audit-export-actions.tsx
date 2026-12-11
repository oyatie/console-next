// SPDX-License-Identifier: LicenseRef-Proprietary
import { Download } from "lucide-react";
import { t } from "@console/i18n";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import type { AuditAttestation, AuditExportFormat } from "../api";
import s from "./audit.module.css";

export function AuditAttestationBanner({ attestation }: { attestation: AuditAttestation }) {
  return attestation.ok ? (
    <Banner
      tone={attestation.unsealed_tail ? "warn" : "ok"}
      title={t(attestation.unsealed_tail ? "audit.attestation.unsealed" : "audit.attestation.ok")}
    />
  ) : (
    <Banner tone="danger" title={t("audit.attestation.tampered", { kind: attestation.kind })}>
      {attestation.first_bad_seq != null ? t("audit.attestation.seq", { seq: attestation.first_bad_seq }) : undefined}
    </Banner>
  );
}

export function AuditExportActions({
  pending,
  nextBatch,
  onExport,
}: {
  pending: boolean;
  nextBatch: { format: AuditExportFormat; cursor: string } | null;
  onExport: (format: AuditExportFormat, cursor?: string) => void;
}) {
  return (
    <div className={s.footActions}>
      <Button size="sm" disabled={pending} onClick={() => onExport("csv")}>
        <Download size={14} aria-hidden="true" />
        {t("audit.log.export.csv")}
      </Button>
      <Button size="sm" disabled={pending} onClick={() => onExport("jsonl")}>
        <Download size={14} aria-hidden="true" />
        {t("audit.log.export.jsonl")}
      </Button>
      {nextBatch && (
        <Button
          size="sm"
          variant="primary"
          disabled={pending}
          onClick={() => onExport(nextBatch.format, nextBatch.cursor)}
        >
          {t("audit.log.export.nextBatch")}
        </Button>
      )}
    </div>
  );
}
