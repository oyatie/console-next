// SPDX-License-Identifier: LicenseRef-Proprietary
import { lstat, readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { referenceFiles } from "./build.mjs";

const media = {
  "index.html": ["text/html"],
  "en.html": ["text/html"],
  "openapi.json": ["application/json"],
  "style.css": ["text/css"],
  "search.js": ["text/javascript", "application/javascript"],
};

// These are identity checks against one reviewed candidate. Never return the
// actual body, a diff, unexpected file names or vendor response headers.
async function matches(response, expected) {
  const bytes = Buffer.from(expected);
  if (!response.body) return false;
  let offset = 0;
  for await (const part of response.body) {
    if (!bytes.subarray(offset, offset + part.length).equals(part)) return false;
    offset += part.length;
  }
  return offset === bytes.length;
}

export function publicReferenceChecks() {
  const checks = [];
  for (const [site, files] of Object.entries(referenceFiles())) {
    for (const [name, expected] of Object.entries(files)) {
      if (name === "_headers") continue;
      checks.push([site, name === "index.html" ? "/" : "/" + name, media[name],
        async res => {
          for (const line of files._headers.trim().split("\n").slice(1)) {
            const split = line.indexOf(":");
            const key = line.slice(0, split).trim();
            if (split < 1 || res.headers.get(key) !== line.slice(split + 1).trim()) return "expected header missing or changed " + key;
          }
          if (!await matches(res, expected)) return "published content differs from candidate";
        }]);
    }
  }
  return checks;
}

export async function checkPreview(root) {
  const results = [];
  for (const [site, files] of Object.entries(referenceFiles())) {
    const dir = join(root, site);
    const contents = Object.keys(files);
    try {
      if (!(await lstat(root)).isDirectory() || !(await lstat(dir)).isDirectory()) throw Error();
      const entries = await readdir(dir, { withFileTypes: true });
      if (entries.some(entry => !entry.isFile() || !Object.hasOwn(files, entry.name))) throw Error();
    } catch {
      results.push({ site, issue: "missing directory, unexpected entry or link" });
      continue;
    }
    for (const name of contents) {
      const path = join(dir, name);
      const result = { site, name };
      try {
        const meta = await lstat(path);
        if (!meta.isFile() || meta.nlink !== 1 || meta.size !== Buffer.byteLength(files[name]) ||
            !(await readFile(path)).equals(Buffer.from(files[name]))) {
          result.issue = "invalid or changed artifact";
        }
      } catch {
        result.issue = "missing or unreadable artifact";
      }
      results.push(result);
    }
  }
  return results;
}
