// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import policy from "./release-admission-policy.json" with { type: "json" };

const files = ["package.json", "package-lock.json"];

// Never infer eligibility from a PR title or a group label. Rebuild the only two
// allowed files from the trusted dev tree and compare every byte of the result.
export function nodePatch([manifest, lock], contents) {
  const name = "@types/node", key = "node_modules/" + name;
  const before = lock.packages[key];
  const after = JSON.parse(contents[1])?.packages?.[key];
  if (typeof after?.version !== "string" || typeof after.integrity !== "string") return false;
  const patch = /^(\d+\.\d+)\.(0|[1-9]\d*)$/;
  const old = patch.exec(before?.version), next = patch.exec(after?.version);
  if (!old || !next || old[1] !== next[1] || Number(next[2]) <= Number(old[2])) return false;
  if (!before.dev || before.hasInstallScript || !/^sha512-[A-Za-z0-9+/]{86}==$/.test(after.integrity) ||
      before.integrity === after.integrity) return false;
  const expected = structuredClone([manifest, lock]);
  for (const pkg of [expected[0], expected[1].packages[""]]) {
    if (pkg.devDependencies?.[name] !== "^" + before.version) return false;
    pkg.devDependencies[name] = "^" + after.version;
  }
  Object.assign(expected[1].packages[key], {
    version: after.version, integrity: after.integrity,
    resolved: "https://registry.npmjs.org/@types/node/-/node-" + after.version + ".tgz",
  });
  return expected.every((file, i) => JSON.stringify(file, null, 2) + "\n" === contents[i]);
}

export function holdReason(pr, base) {
  if (pr.author?.__typename !== "Bot" || pr.author.login !== "dependabot" ||
      pr.headRepository?.nameWithOwner !== policy.repository) return "Untrusted source";
  if (pr.isInMergeQueue) return "Already queued";
  if (pr.isDraft || (pr.reviewDecision && pr.reviewDecision !== "APPROVED")) return "Needs review";
  if (!pr.headRefName.startsWith("dependabot/npm_and_yarn/dev/") || pr.files.totalCount !== files.length ||
      !files.every(file => pr.files.nodes.some(f => f.path === file && f.changeType === "MODIFIED"))) return "Manual dependency review";
  const commit = pr.commits.nodes[0]?.commit;
  if (pr.commits.totalCount !== 1 || commit?.oid !== pr.headRefOid || commit.author?.user?.login !== "dependabot[bot]" ||
      !commit.signature?.isValid || !commit.signature.wasSignedByGitHub) return "Needs one signed Dependabot commit";
  if (pr.baseRefOid !== base || commit.parents.totalCount !== 1 || commit.parents.nodes[0]?.oid !== base) return "Refresh against dev";
  const rollup = commit.statusCheckRollup;
  if (pr.mergeStateStatus !== "CLEAN" || rollup?.state !== "SUCCESS") return "Checks or merge requirements outstanding";
  const { nodes, totalCount } = rollup.contexts;
  if (nodes.length !== totalCount || !nodes.every(c => c.status === "COMPLETED" &&
      ["SUCCESS", "SKIPPED", "NEUTRAL"].includes(c.conclusion))) return "Incomplete or failing checks";
  if (!policy.required_checks.every(check => nodes.some(c => c.name === check.context &&
      c.conclusion === "SUCCESS" && c.checkSuite?.app?.databaseId === check.integration_id))) return "Missing required checks";
  return null;
}

const query = `query($owner:String!, $repo:String!) {
  repository(owner:$owner, name:$repo) {
    pullRequests(baseRefName:"dev", states:OPEN, first:50) {
      pageInfo { hasNextPage }
      nodes {
        id number author { __typename login } headRepository { nameWithOwner }
        isDraft isInMergeQueue reviewDecision mergeStateStatus baseRefOid headRefOid headRefName
        files(first:2) { totalCount nodes { path changeType } }
        commits(last:1) { totalCount nodes { commit {
          oid author { user { login } } signature { isValid wasSignedByGitHub }
          parents(first:1) { totalCount nodes { oid } }
          statusCheckRollup { state contexts(first:100) { totalCount nodes {
            ... on CheckRun { name status conclusion checkSuite { app { databaseId } } }
          } } }
        } } }
      }
    }
  }
}`;

async function openPulls(github) {
  const [owner, repo] = policy.repository.split("/");
  const { repository } = await github.graphql(query, { owner, repo });
  if (repository.pullRequests.pageInfo.hasNextPage) throw new Error("Incomplete dev PR list");
  return repository.pullRequests.nodes;
}

// The reviewed bytes are immutable at this head. The target, checks, reviews and queue can change.
export async function stillEligible(github, base, id, head) {
  const pr = (await openPulls(github)).find(p => p.id === id);
  return Boolean(pr && pr.headRefOid === head && holdReason(pr, base) === null);
}

export async function review(github, base) {
  const [owner, repo] = policy.repository.split("/");
  const trusted = files.map(file => JSON.parse(readFileSync(file, "utf8")));
  const rows = [];
  for (const pr of await openPulls(github)) {
    if (pr.author?.login !== "dependabot") continue;
    let reason = holdReason(pr, base);
    if (!reason) {
      const contents = await Promise.all(files.map(async path => {
        const { data } = await github.rest.repos.getContent({ owner, repo, path, ref: pr.headRefOid });
        return Buffer.from(data.content, "base64").toString("utf8");
      }));
      if (!nodePatch(trusted, contents)) reason = "Outside the Node declarations patch policy";
    }
    rows.push({ number: pr.number, id: pr.id, head: pr.headRefOid, reason });
  }
  return rows;
}
