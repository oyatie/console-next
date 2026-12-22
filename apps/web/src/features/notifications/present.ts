// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";

export const categoryLabel = (category: string) =>
  category === "platform.request.update" ? t("cases.title") : category;
