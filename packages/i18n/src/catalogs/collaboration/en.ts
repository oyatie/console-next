// SPDX-License-Identifier: LicenseRef-Proprietary
import { enPolls } from "../en/polls";
import { enNotificationCenter } from "../en/notification-center";
import { enNotificationRefusals } from "../en/notifications";

import { enMailSettings } from "../en/mail-settings";
export const enCollaboration = { ...enMailSettings, ...enPolls, ...enNotificationCenter, ...enNotificationRefusals } as const;
