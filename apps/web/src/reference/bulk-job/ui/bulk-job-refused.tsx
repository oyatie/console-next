// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { JOB_WORDS, jobRefusalText, type BulkJobRefusal, type JobAct } from "../api";

/** Beside a job's receipt: everyone it refused, each with why and what to do first; named by how many it refused in all. */
export function BulkJobRefused({ refused, total, copy }: { refused: readonly BulkJobRefusal[]; total: number; copy: JobAct["copy"] }) {
  return (
    <ul className="list-plain" aria-label={t(JOB_WORDS[copy].refused, { count: total })}>
      {refused.map((r) => (
        <li key={r.id} className="row">
          <bdi className="grow">{r.name}</bdi>
          <bdi className="muted">{jobRefusalText(copy, r.code) ?? r.message ?? t("crud.refused.unknown")}</bdi>
        </li>
      ))}
    </ul>
  );
}
