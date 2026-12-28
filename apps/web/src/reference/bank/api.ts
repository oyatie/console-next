// SPDX-License-Identifier: LicenseRef-Proprietary
import { get } from "../../lib/query";

/** The banks a salary can be paid into. It changes with a release only, so it is read once. */
export const bankListQuery = { ...get("/api/v1/ref/lists/{key}/codes", { params: { path: { key: "bank" }, query: { q: "" } } }), staleTime: Infinity };
