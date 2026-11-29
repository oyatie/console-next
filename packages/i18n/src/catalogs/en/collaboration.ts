// SPDX-License-Identifier: LicenseRef-Proprietary
import { enPolls } from "./polls";
import { enNotificationCenter } from "./notification-center";

export const enCollaboration = { ...enPolls, ...enNotificationCenter } as const;
