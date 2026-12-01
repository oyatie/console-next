// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { EmptyState } from "../ui/empty-state";
import { buttonClass } from "../ui/button/button-class";

export function NotFound() {
  return <main className="page"><EmptyState
    title={t("common.notFound.title")}
    reason={t("common.notFound.reason")}
    actions={<Link to="/" className={buttonClass("primary")}>{t("common.notFound.action")}</Link>}
  /></main>;
}
