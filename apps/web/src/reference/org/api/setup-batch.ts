// Shared setup batch writes and their undo, used by organization and legal-entity registration.
import { api, unwrap } from "@console/api";
import type { EntitySetupBatchRequest, OrgSetupOp } from "@console/api/pending";
import { get, type PathPrefix } from "../../../lib/query";
import { outcomeUnknown } from "../../../lib/react/command";
import { setWorkplaceCode, setWorkplaceHead, stepKey } from "../../entity/api";

/** Every read a setup batch can change (the tree, the entity records, the setup rail and the history). */
export const BATCH_READS: PathPrefix[] = ["/api/v1/org-structure", "/api/v1/entity-setup", "/api/v1/legal-entities", "/api/v1/workplaces", "/api/v1/onboarding", "/api/v1/org-units"];

const once = (key: string) => ({ "Idempotency-Key": key });
export const entityBatch = (body: EntitySetupBatchRequest, key?: string) =>
  unwrap(api.POST("/api/v1/entity-setup/batches", { params: { header: key ? once(key) : undefined }, body }));
export const applyOrgBatch = (key: string, ops: OrgSetupOp[]) => unwrap(api.POST("/api/v1/org-structure/batches", { params: { header: once(key) }, body: { ops } }));
export const undoOrgBatch = (key: string, batchId: string) => unwrap(api.POST("/api/v1/org-structure/batches/{batchId}/undo", { params: { header: once(key), path: { batchId } } }));
export const undoEntityBatch = (key: string, batchId: string) => unwrap(api.POST("/api/v1/entity-setup/batches/{batchId}/undo", { params: { header: once(key), path: { batchId } } }));

/** What undoing a batch would do to people, rehearsed by the undo itself and refused with its codes. */
export const orgUndoQuery = (batchId: string) => get("/api/v1/org-structure/batches/{batchId}/undo", { params: { path: { batchId } } });
export const entityUndoQuery = (batchId: string) => get("/api/v1/entity-setup/batches/{batchId}/undo", { params: { path: { batchId } } });

/** A workplace's head or code, which no batch takes: written by itself, and `from` written back by the commit's undo. */
export type SiteWrite = { id: string; name: string; field: "head" | "code"; from: string | null; to: string };
const writeSite = (key: string, w: SiteWrite, value: string | null) => (w.field === "head" ? setWorkplaceHead : setWorkplaceCode)(key, w.id, value);
/** The batches take the steps before it. */
const SITE_STEP = 3;
/** Writes each in turn. One the server refuses holds nothing else back: the receipt names it with its reason. One without an answer is not refused: the command stays open and sends them again under the same keys. */
export async function writeSites(key: string, writes: SiteWrite[]) {
  const sites: SiteWrite[] = [];
  const unwritten: (SiteWrite & { error: unknown })[] = [];
  for (const [i, w] of writes.entries())
    try {
      await writeSite(stepKey(key, SITE_STEP + i), w, w.to);
      sites.push(w);
    } catch (error) {
      if (outcomeUnknown(error)) throw error;
      unwritten.push({ ...w, error });
    }
  return { sites, unwritten };
}

/** What a commit recorded: the receipts to undo, newest first, and the workplaces' heads and codes with those refused. */
export type Committed = { orgBatchId: string | null; entityBatchId: string | null; workplaceIds: Record<string, string> } & Partial<Awaited<ReturnType<typeof writeSites>>>;

/**
 * Undoes a commit: its departments first, whose undo can be refused, then the workplaces' heads and codes, and last its new
 * workplaces. A head or code somebody has set since is theirs and stays.
 */
export async function undoCommitted(key: string, c: Committed) {
  if (c.orgBatchId) await undoOrgBatch(stepKey(key, 1), c.orgBatchId);
  if (c.sites?.length) {
    const { entities } = await unwrap(api.GET("/api/v1/org-structure"));
    const now = new Map(entities.flatMap((e) => e.children.map((site) => [site.id, { head: site.head?.employee_id, code: site.code }] as const)));
    for (const [i, w] of c.sites.toReversed().entries()) if (now.get(w.id)?.[w.field] === w.to) await writeSite(stepKey(key, SITE_STEP + i), w, w.from);
  }
  if (c.entityBatchId) await undoEntityBatch(stepKey(key, 2), c.entityBatchId);
}

