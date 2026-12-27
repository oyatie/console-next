// SPDX-License-Identifier: LicenseRef-Proprietary
import { createContext } from "react";

/** True where the window's own strip says that the line is gone, so that no read says it again above its content. */
export const LineStripContext = createContext(false);
