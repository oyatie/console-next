// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap } from "@console/api";
import type { CatalogCommand } from "./domain/catalog-draft";
import { get } from "../../lib/query";

export const PAGE_SIZE = 25;
export const views = ["frameworks", "regulations", "obligations", "controls"] as const;
export type View = typeof views[number];

const frameworkPath = "/api/v1/compliance/frameworks";
const regulationPath = "/api/v1/compliance/regulations";
const obligationPath = "/api/v1/compliance/obligations";
const controlPath = "/api/v1/compliance/framework-controls";
const regulationLinkPath = "/api/v1/compliance/obligation-regulation-links";
const coveragePath = "/api/v1/compliance/control-obligation-coverage";
export const catalogPaths = [frameworkPath, regulationPath, obligationPath, controlPath, regulationLinkPath, coveragePath] as const;
const pageQuery = (page: number, q?: string) => ({ offset: page * PAGE_SIZE, limit: PAGE_SIZE, q: q || undefined });
export const frameworksQuery = (page: number, q?: string) => get(frameworkPath, { params: { query: pageQuery(page, q) } });
export const regulationsQuery = (page: number, q?: string) => get(regulationPath, { params: { query: pageQuery(page, q) } });
export const obligationsQuery = (page: number, branch?: string, q?: string) => get(obligationPath, { params: { query: { ...pageQuery(page, q), branch_id: branch } } });
export const controlsQuery = (page: number, framework: string, q?: string) => get(controlPath, { params: { query: { ...pageQuery(page, q), framework_id: framework } } });

export async function saveCatalog(command: CatalogCommand, key: string) {
  const params = { header: { "Idempotency-Key": key } };
  try {
    switch (command.action) {
      case "framework": return await unwrap(api.POST(frameworkPath, { params, body: command.body }));
      case "regulation": return await unwrap(api.POST(regulationPath, { params, body: command.body }));
      case "obligation": return await unwrap(api.POST(obligationPath, { params, body: command.body }));
      case "control": return await unwrap(api.POST(controlPath, { params, body: command.body }));
      case "regulationLink": return await unwrap(api.POST(regulationLinkPath, { params, body: command.body }));
      case "coverage": return await unwrap(api.POST(coveragePath, { params, body: command.body }));
    }
  } catch (error) {
    if (!(error instanceof ApiError && error.status === 409 && error.code === "command_applied")) throw error;
    return null;
  }
}
