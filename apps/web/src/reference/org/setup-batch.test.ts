// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeEach, expect, test, vi } from "vitest";
import { ApiError } from "@console/api";
import { undoCommitted, type Committed, type SiteWrite } from "./api/setup-batch";

const { post, get, put } = vi.hoisted(() => ({ post: vi.fn(), get: vi.fn(), put: vi.fn() }));
vi.mock("@console/api", async (original) => ({ ...await original<typeof import("@console/api")>(), api: { POST: post, GET: get, PUT: put } }));

const answer = (data: unknown) => ({ data, response: new Response() });
const site = (id: string, code: string) => ({ id, name: id, code, head: null, children: [] });
const code = (id: string, from: string | null, to: string): SiteWrite => ({ id, name: id, field: "code", from, to });
/** What an import wrote: departments, the codes of two standing workplaces and of a new one, and that new one. */
const committed: Committed = { orgBatchId: "O", entityBatchId: "E", workplaceIds: { wp1: "new" }, sites: [code("one", "A", "1"), code("two", "B", "2"), code("new", null, "3")], unwritten: [] };
/** The batches undone and the codes written, in order. */
const done = () => [...post.mock.calls.map(([, o]) => o.params.path.batchId as string), ...put.mock.calls.map(([, o]) => `${o.params.path.workplaceId}=${o.body.code}`)];

beforeEach(() => {
  vi.resetAllMocks();
  post.mockResolvedValue(answer({}));
  put.mockResolvedValue(answer({}));
  get.mockResolvedValue(answer({ entities: [{ children: [site("one", "1"), site("two", "2"), site("new", "3")] }] }));
});

test("a value the server refuses to put back is named and holds nothing else back", async () => {
  const error = new ApiError(422, "validation", "");
  put.mockResolvedValueOnce(answer({})).mockRejectedValueOnce(error);
  expect(await undoCommitted("key-0000", committed)).toEqual({ changed: [], refused: [{ ...code("two", "2", "B"), error }] });
  expect(done()).toEqual(["O", "E", "new=null", "two=B", "one=A"]);
});

test("a value somebody has changed since stays and is named; one of a new workplace goes with it", async () => {
  get.mockResolvedValue(answer({ entities: [{ children: [site("one", "theirs"), site("two", "2"), site("new", "theirs")] }] }));
  expect(await undoCommitted("key-0000", committed)).toEqual({ changed: [code("one", "1", "A")], refused: [] });
  expect(done()).toEqual(["O", "E", "two=B"]);
});

test("a second press goes on where the first was refused", async () => {
  post.mockResolvedValueOnce(answer({})).mockRejectedValueOnce(new ApiError(409, "record_in_use", ""));
  await expect(undoCommitted("key-0000", committed)).rejects.toMatchObject({ code: "record_in_use" });
  post.mockReset().mockRejectedValueOnce(new ApiError(409, "batch_already_undone", "")).mockResolvedValueOnce(answer({}));
  put.mockClear();
  get.mockResolvedValue(answer({ entities: [{ children: [site("one", "A"), site("two", "B"), { ...site("new", ""), code: null }] }] }));
  expect(await undoCommitted("key-0001", committed)).toEqual({ changed: [], refused: [] });
  expect(done()).toEqual(["O", "E"]);
});
