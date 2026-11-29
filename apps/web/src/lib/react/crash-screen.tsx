// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, type ComponentType } from "react";
import { t } from "@console/i18n";
import { EmptyState } from "../../ui/empty-state";
import { localChunk, reloadPage } from "../chunk-guard";

const CrashDetails = lazy<ComponentType<{ error: unknown }>>(() => localChunk(import("./crash-details")).then(m => ({ default: m.CrashDetails }), () => ({ default: () => null })));

export function CrashScreen({ error }: { error: unknown }) {
  return <main className="page"><EmptyState alert title={t("common.crashed.title")} reason={t("common.crashed.reason")}
    actions={<button type="button" className="btn btn--primary" onClick={reloadPage}>{t("common.crashed.action")}</button>}
    meta={<Suspense fallback={null}><CrashDetails error={error} /></Suspense>} /></main>;
}
