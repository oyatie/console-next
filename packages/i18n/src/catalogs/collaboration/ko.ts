// SPDX-License-Identifier: LicenseRef-Proprietary
import { koPolls } from "../ko/polls";
import { koNotificationCenter } from "../ko/notification-center";
import { koNotificationRefusals } from "../ko/notifications";

import { koMailSettings } from "../ko/mail-settings";
export const koCollaboration = { ...koMailSettings, ...koPolls, ...koNotificationCenter, ...koNotificationRefusals } as const;
