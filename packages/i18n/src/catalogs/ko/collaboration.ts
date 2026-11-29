// SPDX-License-Identifier: LicenseRef-Proprietary
import { koPolls } from "./polls";
import { koNotificationCenter } from "./notification-center";

import { koMailSettings } from "./mail-settings";
export const koCollaboration = { ...koMailSettings, ...koPolls, ...koNotificationCenter } as const;
