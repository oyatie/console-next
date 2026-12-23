// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t } from "@console/i18n";

/**
 * A notice whose body is a versioned template key (`payroll_run.sole_holder.recorded.v1`) reads in the reader's
 * language from the catalog, and as a plain "new notification" when this build does not know the key yet; any
 * other body is shown as the server wrote it.
 */
export const noticeText = (text: string): string => {
  if (!/^[a-z0-9_-]+(\.[a-z0-9_-]+)+\.v\d+$/.test(text)) return text;
  const id = `notificationCenter.template.${text}`;
  return t(isMessageId(id) ? id : "notificationCenter.template.unknown");
};
