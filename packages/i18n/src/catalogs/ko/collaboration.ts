// SPDX-License-Identifier: LicenseRef-Proprietary
import { koPolls } from "./polls";
import { koNotificationCenter } from "./notification-center";

export const koCollaboration = { ...koPolls, ...koNotificationCenter } as const;
