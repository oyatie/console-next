// SPDX-License-Identifier: LicenseRef-Proprietary
import { enPolls } from "./polls";
import { enNotificationCenter } from "./notification-center";

import { enMailSettings } from "./mail-settings";
export const enCollaboration = { ...enMailSettings, ...enPolls, ...enNotificationCenter } as const;
