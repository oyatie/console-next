// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeEach, describe, expect, test, vi } from "vitest";

const hoisted = vi.hoisted(() => ({
  getMock: vi.fn(),
  postMock: vi.fn(),
}));

vi.mock("@console/api", () => {
  class ApiError extends Error {
    status: number;
    code: string;
    refusals: unknown[];
    constructor(status: number, code: string, message: string, refusals: unknown[] = []) {
      super(message);
      this.status = status;
      this.code = code;
      this.refusals = refusals;
    }
  }
  return {
    ApiError,
    api: { GET: hoisted.getMock, POST: hoisted.postMock },
    assertPasskey: vi.fn(),
    unwrap: async <T>(p: Promise<{ data?: T; error?: unknown }>) => {
      const res = await p;
      if (res.error) throw res.error;
      return res.data as T;
    },
  };
});

import { readIdentity } from "../../lib/query";
import { entityPeopleQuery, submitCloseExits } from "./api";

beforeEach(() => {
  hoisted.getMock.mockReset();
  hoisted.postMock.mockReset();
});

describe("entityPeopleQuery", () => {
  test("preserves /api/v1/employees key prefix and paginates through all >1000 cursor pages", async () => {
    const page1Items = Array.from({ length: 1000 }, (_, i) => ({ id: `e-${i}`, name: `Person ${i}` }));
    const page2Items = Array.from({ length: 250 }, (_, i) => ({ id: `e-${1000 + i}`, name: `Person ${1000 + i}` }));
    hoisted.getMock
      .mockResolvedValueOnce({
        data: { roster_stamp: "b".repeat(64), items: page1Items, total: 1250, limit: 1000, offset: 0, next_cursor: "cur-1" },
      })
      .mockResolvedValueOnce({
        data: { items: page2Items, total: 1250, limit: 1000, offset: 0, next_cursor: null },
      });

    const descriptor = entityPeopleQuery("entity-1");
    expect(readIdentity(descriptor)).toContain('"/api/v1/employees"');
    const result = await descriptor.queryFn();

    expect(hoisted.getMock).toHaveBeenCalledTimes(2);
    expect(hoisted.getMock).toHaveBeenNthCalledWith(1, "/api/v1/employees", {
      params: {
        query: {
          legal_entity_id: "entity-1",
          status: ["ACTIVE", "ON_LEAVE", "UNKNOWN", "PRE_HIRE"],
          sort: "name",
          limit: 1000,
          with_roster_stamp: true,
        },
      },
    });
    expect(result.roster_stamp).toBe("b".repeat(64));
    expect(hoisted.getMock).toHaveBeenNthCalledWith(2, "/api/v1/employees", {
      params: {
        query: {
          legal_entity_id: "entity-1",
          status: ["ACTIVE", "ON_LEAVE", "UNKNOWN", "PRE_HIRE"],
          sort: "name",
          limit: 1000,
          cursor: "cur-1",
        },
      },
    });
    expect(result.items).toHaveLength(1250);
    expect(result.total).toBe(1250);
    expect(result.next_cursor).toBeNull();
  });

  test("terminates when next_cursor repeats or page returns empty items", async () => {
    hoisted.getMock
      .mockResolvedValueOnce({
        data: { items: [{ id: "e-1", name: "Person 1" }], total: 2, limit: 1000, offset: 0, next_cursor: "cur-loop" },
      })
      .mockResolvedValueOnce({
        data: { items: [{ id: "e-2", name: "Person 2" }], total: 2, limit: 1000, offset: 0, next_cursor: "cur-loop" },
      });

    const res1 = await entityPeopleQuery("entity-loop").queryFn();
    expect(hoisted.getMock).toHaveBeenCalledTimes(2);
    expect(res1.items).toHaveLength(2);

    hoisted.getMock.mockReset();
    hoisted.getMock.mockResolvedValueOnce({
      data: { items: [], total: 0, limit: 1000, offset: 0, next_cursor: "cur-empty" },
    });

    const res2 = await entityPeopleQuery("entity-empty").queryFn();
    expect(hoisted.getMock).toHaveBeenCalledTimes(1);
    expect(res2.items).toHaveLength(0);
  });
});

describe("submitCloseExits", () => {
  // Everyone at the entity, any number, goes to the server once: the job reports them in batches.
  test("sends everyone at the entity as one job under the intent's key, by the filter that read them", async () => {
    hoisted.postMock.mockResolvedValueOnce({ data: { id: "job-1", act: "exit_report", state: "queued", total: 1250 } });
    const job = await submitCloseExits("entity-1", 1250, "b".repeat(64), { date: "2026-11-30", reason: "ENTITY_CLOSE", note: "Entity closing" }, "close-intent-key-0001");
    expect(job.id).toBe("job-1");
    expect(hoisted.postMock).toHaveBeenCalledTimes(1);
    const [path, init] = hoisted.postMock.mock.calls[0]!;
    expect(path).toBe("/api/v1/hr/exit-cases/bulk");
    expect(init.params.header).toEqual({ Prefer: "respond-async", "Idempotency-Key": "close-intent-key-0001" });
    expect(init.body.items).toBeUndefined();
    expect(init.body.selection).toEqual({ query: { legal_entity_id: "entity-1", status: "ACTIVE,ON_LEAVE,UNKNOWN,PRE_HIRE" }, exclude_employee_ids: [], expected_count: 1250, expected_roster_stamp: "b".repeat(64) });
    expect(init.body).toMatchObject({ effective_exit_date: "2026-11-30", exit_reason_code: "ENTITY_CLOSE", site_manager_note: "Entity closing" });
  });
});
