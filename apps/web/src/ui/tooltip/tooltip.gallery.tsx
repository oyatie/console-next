// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { tg } from "@console/i18n/gallery";
import { Button } from "../button/button";
import { Tooltip } from "./tooltip";

export const order = 151;

/** Keyboard-focusable and hoverable tooltips across placements. */
export default function TooltipGallery() {
  return (
    <section className="card gallery__section">
      <h2 className="toolbar__title">{t("common.more")}</h2>
      <div className="row">
        <Tooltip content={tg("banner.info")} placement="top" defaultOpen>
          <Button size="sm" variant="secondary">{tg("buttonSize.more")}</Button>
        </Tooltip>
        <Tooltip content={tg("field.payHint")} placement="bottom">
          <Button size="sm" variant="secondary">{tg("field.pay")}</Button>
        </Tooltip>
        <Tooltip content={tg("date.basis")} placement="end">
          <Button size="sm" variant="ghost">{tg("date.effective")}</Button>
        </Tooltip>
      </div>
    </section>
  );
}
