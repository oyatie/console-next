// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { JOB_WORDS, jobRefusalText, type BulkJobRefusal, type JobAct } from "../api";

/** Beside a job's receipt: everyone it refused, each with why and what to do first. */
export function BulkJobRefused({ refused, copy }: { refused: readonly BulkJobRefusal[]; copy: JobAct["copy"] }) {
  return (
    <ul className="list-plain" aria-label={t(JOB_WORDS[copy].refused, { count: refused.length })}>
      {refused.map((r) => (
        <li key={r.id} className="row">
          <bdi className="grow">{r.name}</bdi>
          <bdi className="muted">{jobRefusalText(copy, r.code) ?? r.message ?? t("crud.refused.unknown")}</bdi>
        </li>
      ))}
    </ul>
  );
}
