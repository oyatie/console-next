// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";

/** Who acted, or why nobody can be named any more. */
export const auditActor = (row: { emptied_at?: string | null; actor_erased?: boolean }, name: string) =>
  row.emptied_at ? t("audit.actorEmptied") : row.actor_erased ? t("audit.actorErased") : name;
