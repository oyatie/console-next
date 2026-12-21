// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";

const requestUpdate = "platform.request.update";

export const notificationText = (item: { category: string; text: string }) =>
  item.category === requestUpdate ? t("cases.notice") : item.text;

export const categoryLabel = (category: string) =>
  category === requestUpdate ? t("cases.title") : category;
