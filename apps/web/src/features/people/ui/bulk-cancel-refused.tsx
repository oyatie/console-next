// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { cancelRefusalText, type BulkCancelRefusal } from "./bulk-cancel-receipt";

/** Beside the roster's receipt: everyone the bulk registration cancel refused, each with why and what to do first. */
export function BulkCancelRefused({ refused }: { refused: readonly BulkCancelRefusal[] }) {
  return (
    <ul className="list-plain" aria-label={t("crud.bulkCancel.refused", { count: refused.length })}>
      {refused.map((r) => (
        <li key={r.id} className="row">
          <bdi className="grow">{r.name}</bdi>
          <bdi className="muted">{cancelRefusalText(r.code) ?? r.message ?? t("crud.refused.unknown")}</bdi>
        </li>
      ))}
    </ul>
  );
}
