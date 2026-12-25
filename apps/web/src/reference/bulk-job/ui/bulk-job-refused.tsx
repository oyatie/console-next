// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { t } from "@console/i18n";
import { JOB_WORDS, jobRefusalText, type BulkJobRefusal, type JobAct } from "../api";
import s from "./bulk-job.module.css";

/** Beside a job's receipt: everyone it refused, each with why and what to do first; named by how many it refused in all. */
export function BulkJobRefused({ refused, total, copy }: { refused: readonly (BulkJobRefusal & { action?: ReactNode })[]; total: number; copy: JobAct["copy"] }) {
  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Scrollable read content must be keyboard reachable (WCAG 2.1.1).
    <ul className={`list-plain ${s.refused}`} tabIndex={0} aria-label={t(JOB_WORDS[copy].refused, { count: total })}>
      {refused.map((r) => (
        <li key={r.id} className="row">
          <bdi className="grow">{r.name}</bdi>
          <bdi className="muted">{jobRefusalText(copy, r.code) ?? r.message ?? t("crud.refused.unknown")}</bdi>
          {r.action}
        </li>
      ))}
    </ul>
  );
}
