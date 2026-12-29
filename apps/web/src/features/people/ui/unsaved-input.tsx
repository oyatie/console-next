// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";

/** What the first Esc says in a form of the card that holds typed input: `armed` of useDirtyEscape. */
export function UnsavedInput({ armed }: { armed: boolean }) {
  return armed && <p className="muted" role="status">{t("facts.escConfirm")}</p>;
}
