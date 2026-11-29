// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, assertPasskey, unwrap, type components } from "@console/api";
import { get } from "../../../lib/query";
type S = components["schemas"];
export type Asset = S["EquipmentListItem"];
export type NewAsset = S["CreateEquipmentRequest"];
export type AssetPatch = S["UpdateEquipmentRequest"];
export const assetsPath = "/api/v1/equipment/list";
export const assetsQuery = (q: string, offset: number) =>
  get(assetsPath, { params: { query: { q: q || undefined, limit: 25, offset } } });
export const assetQuery = (id: string) => get("/api/v1/equipment/{id}", { params: { path: { id } } });
export const timelineQuery = (id: string) => get("/api/v1/equipment/{id}/timeline-graph", { params: { path: { id } } });
export const versionsQuery = (id: string) => get("/api/v1/equipment/{id}/versions", { params: { path: { id } } });
export const transfersQuery = (id: string) =>
  get("/api/v1/equipment/{id}/ownership-transfer-requests", { params: { path: { id } } });
export const substitutesQuery = (id: string) => get("/api/v1/equipment/{id}/substitutes", { params: { path: { id } } });
export const actionsQuery = (object_id: string) =>
  get("/api/v1/object-actions/catalog", { params: { query: { object_type: "equipment", object_id } } });
export const lookupQuery = (management_no: string) =>
  get("/api/v1/equipment/lookup", { params: { query: { management_no } } });
export const suggestQuery = (q: string) => get("/api/v1/equipment", { params: { query: { q, limit: 10 } } });
const headers = (key: string, revision?: string) => ({
  "Idempotency-Key": key,
  ...(revision ? { "If-Match": `"${revision}"` } : {}),
});
export const createAsset = (body: NewAsset, key: string) =>
  unwrap(api.POST("/api/v1/equipment", { body, headers: headers(key) }));
export const updateAsset = (id: string, body: AssetPatch, key: string, revision: string) =>
  unwrap(api.PATCH("/api/v1/equipment/{id}", { params: { path: { id } }, body, headers: headers(key, revision) }));
export const deleteAsset = (id: string, key: string, revision: string) =>
  unwrap(api.DELETE("/api/v1/equipment/{id}", { params: { path: { id } }, headers: headers(key, revision) }));
export const rollbackAsset = (id: string, version: number, key: string, revision: string) =>
  unwrap(
    api.POST("/api/v1/equipment/{id}/versions/{version}/rollback", {
      params: { path: { id, version } },
      headers: headers(key, revision),
    }),
  );
export const requestTransfer = (id: string, body: S["CreateOwnershipTransferRequest"], key: string) =>
  unwrap(
    api.POST("/api/v1/equipment/{id}/ownership-transfer-requests", {
      params: { path: { id } },
      body,
      headers: headers(key),
    }),
  );
export const decideTransfer = (id: string, body: S["DecideOwnershipTransferRequest"], key: string) =>
  unwrap(
    api.POST("/api/v1/equipment/ownership-transfer-requests/{id}/decisions", {
      params: { path: { id } },
      body,
      headers: headers(key),
    }),
  );
export const assignSubstitute = (body: S["AssignSubstituteRequest"], key: string) =>
  unwrap(api.POST("/api/v1/equipment-substitutions", { body, headers: headers(key) }));
export const returnSubstitute = (id: string, body: S["ReturnSubstituteRequest"], key: string) =>
  unwrap(
    api.POST("/api/v1/equipment-substitutions/{id}/return", { params: { path: { id } }, body, headers: headers(key) }),
  );
export const executeAction = async (object_id: string, input: AssetPatch, key: string, revision: string) =>
  unwrap(
    api.POST("/api/v1/object-actions/execute", {
      headers: headers(key, revision),
      body: {
        action_id: "equipment.update_profile",
        object_type: "equipment",
        object_id,
        input,
        idempotency_key: key,
        step_up: await assertPasskey(),
      },
    }),
  );
export const importAssets = (file: File, key: string) =>
  unwrap(
    api.POST("/api/v1/equipment/import", {
      headers: headers(key),
      body: { file: file.name },
      bodySerializer: () => {
        const form = new FormData();
        form.append("file", file);
        return form;
      },
    }),
  );
