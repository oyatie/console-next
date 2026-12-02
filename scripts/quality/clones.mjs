import ts from "typescript";
import { digest } from "./ratchet.mjs";

const MIN_TOKENS = 100;
const MIN_LINES = 8;
// Rolling hash over interned token ids: the prime modulus is below 2^26, so every product stays an exact double, and
// DROP (BASE^(MIN_TOKENS-1)) is the weight of the token leaving the window.
const MODULUS = 67108859, BASE = 1000003;
const DROP = Array.from({ length: MIN_TOKENS - 1 }).reduce((power) => power * BASE % MODULUS, 1);

export function tokens(text) {
  const scanner = ts.createScanner(ts.ScriptTarget.Latest, true, ts.LanguageVariant.JSX, text);
  const out = [];
  while (scanner.scan() !== ts.SyntaxKind.EndOfFileToken)
    out.push({ text: `${scanner.getToken()}:${scanner.getTokenText()}`, pos: scanner.getTokenPos() });
  return out;
}

// Exact tokens deliberately retain names/literals: near-clones need contextual review.
// Each window is priced in O(1): a rolling hash finds candidates, token ids confirm them, and newlines are counted once.
export function clones(sources) {
  const seen = new Map(), covered = new Map(), findings = {}, ids = new Map();
  for (const { file, text } of sources) {
    const stream = tokens(text);
    const id = stream.map((t) => ids.get(t.text) ?? ids.set(t.text, ids.size).get(t.text));
    const lines = [];
    for (let k = 0, at = 0, count = 0; k < stream.length; k++) {
      for (; at < stream[k].pos; at++) if (text.charCodeAt(at) === 10) count++;
      lines.push(count);
    }
    let hash = 0;
    for (let k = 0; k < MIN_TOKENS - 1 && k < id.length; k++) hash = (hash * BASE + id[k]) % MODULUS;
    for (let i = 0; i + MIN_TOKENS <= stream.length; i++) {
      hash = ((i ? hash - id[i - 1] * DROP % MODULUS + MODULUS : hash) * BASE + id[i + MIN_TOKENS - 1]) % MODULUS;
      if (lines[i + MIN_TOKENS - 1] - lines[i] + 1 < MIN_LINES) continue;
      const bucket = seen.get(hash) ?? [];
      const prior = bucket.find((p) => id.slice(i, i + MIN_TOKENS).every((token, k) => p.id[p.index + k] === token));
      if (!prior) {
        seen.set(hash, [...bucket, { file, stream, id, index: i }]);
        continue;
      }
      if (prior.file === file && i < prior.index + MIN_TOKENS) continue;
      const pair = `${prior.file}:${file}`;
      if (i < (covered.get(pair) ?? 0)) continue;
      let length = MIN_TOKENS;
      while (stream[i + length] && prior.stream[prior.index + length]?.text === stream[i + length].text) length++;
      covered.set(pair, i + length);
      const key = `clone:${pair}:${digest(stream.slice(i, i + MIN_TOKENS).map((t) => t.text).join("\0"))}`;
      findings[key] = (findings[key] ?? 0) + 1;
    }
  }
  return findings;
}
