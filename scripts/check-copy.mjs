#!/usr/bin/env node
// SPDX-License-Identifier: LicenseRef-Proprietary
// Copy gate: user-facing text lives only in packages/i18n catalogs, every catalog id has a reader, and the Korean
// copy uses the words of docs/design/copy-conventions.md (3, below).
//   1. No Hangul in web product source; repository-wide Hangul debt and named exceptions only shrink.
//   2. Fails on a catalog id (ko/<ns>.ts, boot.ts and its boot-<part>.ts fragments) that no source uses.
//      An id counts as used when it appears as a quoted literal, or matches a template literal that starts with a namespace
//      (`exit.action.${k}` uses every `exit.action.*` id). Both over-approximate (comments count,
//      a template prefix covers its siblings), so the gate can miss an unused id but never fails a
//      used one. Ids in scripts/copy-unused-baseline.json may stay unused; the list only shrinks.
//   5. The product glossary (packages/i18n/src/catalogs/glossary.json) holds every Korean and English display string,
//      including the server's message table, to one term per concept (checkGlossary below).
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { IntlMessageFormat } from "intl-messageformat";
import { applyJosa, resolveJosa } from "../packages/i18n/src/josa.ts";
import ts from "typescript";
import { atBase, baselineGrowth, digest, qualityRef, ratchet } from "./quality/ratchet.mjs";
import { HANGUL, checkRepositoryHangul } from "./check-hangul.mjs";

const CATALOGS = "packages/i18n/src/catalogs";
const BASELINE = "scripts/copy-unused-baseline.json";
const MATURITY_BASELINE = "scripts/copy-maturity-baseline.json";
const escape = (s) => s.replace(/[.*+?^$()|[\]\\{}]/g, "\\$&");

const isTest = file => /\.test\.tsx?$/.test(file);

function refusalCodes(sources) {
  return [...new Set(sources.flatMap(({ text }) => [...text
    .split(/#\[cfg\(test\)\]\s*mod tests\s*\{/)[0].replace(/^\s*\/\/.*$/gm, "")
    .matchAll(/"([a-z][a-z0-9_.]*\.refuse\.[a-z0-9_.]+)"/g)].map(match => match[1])))];
}

/** Served refusal ids are also message ids; a raw id is never an explanation. */
export function checkRefusalCopy(sources, catalogs) {
  const codes = refusalCodes(sources);
  return Object.entries(catalogs).flatMap(([locale, entries]) => {
    const copy = new Map(entries.map(entry => [entry.id, entry.text]));
    return [...codes].filter(code => !copy.get(code)?.trim() || copy.get(code)?.trim() === code)
      .map(code => `${locale}: ${code}: served refusal has no catalog copy`);
  });
}

// Governed writes share commit and dismiss copy across every feature, including page-sized forms.
export function checkComposer(file, text) {
  if (/^packages\/i18n\/src\/catalogs\/ko\//.test(file)) return copyEntries(file, text).flatMap((entry) =>
    checkTerms([entry], [], COMPOSER_TERM_RULES).map((p) => `${file}: composer.verb: ${p} [${digest(entry.text)}]`));
  if (!/^apps\/web\/src\/features\/[^/]+\/ui\/.*\.tsx$/.test(file)) return [];
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let write = false, governedBody = false, sheet = false;
  const classify = (node) => {
    if (ts.isCallExpression(node) && /(?:\buse\w*Command|\buseMutation|\buseRegister|\.(?:mutate|POST|PUT|PATCH|DELETE))$/.test(node.expression.getText(source))) write = true;
    if ((ts.isPropertyAssignment(node) || ts.isShorthandPropertyAssignment(node)) && /^(?:effective[_A-Z]\w*|reason(?:_code|Code)?|approval(?:[_A-Z]\w*)?)$/.test(node.name.getText(source).replace(/["']/g, ""))) governedBody = true;
    if (ts.isPropertyAssignment(node) && node.name.getText(source) === "method" && ts.isStringLiteral(node.initializer) && /^(POST|PUT|PATCH|DELETE)$/i.test(node.initializer.text)) write = true;
    if ((ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) && node.tagName.getText(source) === "Sheet") sheet = true;
    ts.forEachChild(node, classify);
  };
  classify(source);
  const governed = /\b(?:Composer|LifecycleFrame|ApprovalCard|recordLifecycleEvent|correctEmployee|changeEmployeeNumber|useRegister|useBulkCommand|useLifecycleCommand|useExitCommand|changeCommands)\b/.test(text) || (write && (sheet || governedBody));
  if (!governed) return [];
  const sharedApprovalCard = source.statements.some(node => ts.isImportDeclaration(node) && ts.isStringLiteral(node.moduleSpecifier)
    && /(?:^|\/)ui\/approval-card\/approval-card$/.test(node.moduleSpecifier.text)
    && node.importClause?.namedBindings && ts.isNamedImports(node.importClause.namedBindings)
    && node.importClause.namedBindings.elements.some(binding => binding.name.text === "ApprovalCard" && (binding.propertyName?.text ?? binding.name.text) === "ApprovalCard"));
  const problems = [];
  const visit = (node) => {
    if (ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) {
      const tag = node.tagName.getText(source);
      const attributes = node.attributes.properties.filter(ts.isJsxAttribute);
      const attr = (name) => attributes.find((a) => a.name.getText(source) === name)?.initializer?.getText(source) ?? "";
      const refuse = (why) => problems.push(`${file}:${source.getLineAndCharacterOfPosition(node.getStart()).line + 1}: composer.verb: ${why}; use Composer's typed action and canonical dismiss [${digest(node.getText(source))}]`);
      if (["LifecycleFrame", "Sheet"].includes(tag) || (tag === "ApprovalCard" && !sharedApprovalCard)) refuse("parallel governed frame");
      if (tag === "Composer" && attributes.some((a) => ["commit", "dismissLabel", "actions"].includes(a.name.getText(source)))) refuse("per-screen commit/dismiss label");
      if (tag === "Button" || tag === "button") {
        if ((/^["']submit["']$/.test(attr("type")) || (governed && /\.(?:mutate|submit)\(/.test(attr("onClick")))) && !node.parent.getText(source).includes("commitLabel(")) refuse("per-screen commit control");
        if (governed && /\b(?:onClose|close)\b/.test(attr("onClick")) && ts.isJsxOpeningElement(node)) {
          const label = node.parent.children.map((c) => c.getText(source)).join("");
          if (!/^\{t\("composer.dismiss"\)\}$/.test(label)) refuse("noncanonical dismiss label");
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return problems;
}

const COMPOSER_ALLOW = "scripts/composer-allow.json";
export function checkComposerAllow(findings, allow, ceiling = allow) {
  const key = (p) => p.replace(/:\d+: composer\.verb:/, ": composer.verb:");
  const counts = (items) => items.reduce((out, item) => { const id = key(item); out[id] = (out[id] ?? 0) + 1; return out; }, {});
  return [...baselineGrowth(counts(allow), counts(ceiling)), ...ratchet(counts(findings), counts(allow))].map((p) => `${COMPOSER_ALLOW}: ${p}`);
}

// The quoted keys of a catalog file's object literal(s).
export const catalogIds = (text) => [...text.matchAll(/^\s*(["'])([^"']+)\1:/gm)].map((m) => m[2]);

// ids: catalog ids; sources: source file texts; baseline: ids allowed to stay unused.
// Returns the problem lines (empty = pass).
export function checkUnused(ids, sources, baseline) {
  const text = sources.join("\n");
  const literals = new Set([...text.matchAll(/(["'`])([a-z][\w-]*(?:\.[\w-]+)+)\1/g)].map((m) => m[2]));
  // interpolations match `.+`, so `enum.${e.type}.${v}` marks every enum.* id used;
  // resolve the toned()/values() type names in lib/labels.ts if unused enum ids start to matter.
  const templates = [...text.matchAll(/`([a-z][\w-]*\.[^`]*?\$\{[^`]*)`/g)].map(
    (m) => new RegExp(`^${m[1].split(/\$\{[^}]*\}/).map(escape).join(".+")}$`),
  );
  const used = (id) => literals.has(id) || templates.some((r) => r.test(id));
  const all = new Set(ids);
  const allowed = new Set(baseline);
  const problems = [];
  for (const id of all) if (!used(id) && !allowed.has(id)) problems.push(`${id}: no source uses this catalog id; delete it from ko/en (or boot.ts), or add it to ${BASELINE} with owner approval`);
  for (const id of allowed) {
    if (!all.has(id)) problems.push(`${BASELINE}: "${id}" is no longer a catalog id; remove it from the baseline`);
    else if (used(id)) problems.push(`${BASELINE}: "${id}" is now used; remove it from the baseline`);
  }
  return problems;
}

// 3. Word gate (docs/design/copy-conventions.md): the verb table and the glossary as banned forms, each naming the
//    canonical word. Korean copy uses TERM_RULES; English catalogs use EN_TERM_RULES (keys and comments are free).
//    Legitimate Korean uses live in scripts/copy-terms-allow.json; stale entries fail, so the list only shrinks.
//    Context comes from the catalog id; rendered walk text is checked separately below.
const MATURITY_RULES = [
  { rule: "verb.지정", re: /(?<![가-힣])(?:정하면|정함|정해짐|정한 값)/, when: ({ id }) => /^(?:entity|entityCreate|entityQuick|entityRecord|workplace)\./.test(id), use: "지정 · 선택 · 입력 (by object)" },
  { rule: "empty.표시", re: /^(?!—$).+/, when: ({ id }) => /^(?:workplace\.(?:kind\.unset|code\.none)|entityOps\.info\.none)$/.test(id), use: "— for an empty field" },
  { rule: "prose.인원정의", re: /인원은|인원입니다/, when: ({ id }) => /^(?:structure|orgPropose)\./.test(id) && !/^structure\.(?:headcount\.basis|export\.stamp)$/.test(id), use: "the shared headcount basis behind 이유 보기" },
  { rule: "prose.되돌리기", re: /바로 적용|되돌릴 수|되돌리기/, when: ({ id }) => /^(?:structure|orgPropose)\./.test(id) && !/\.(?:consequence|undo|redo|receipt)(?:\.|$)/.test(id), use: "consequences on the action, not standing prose" },
  { rule: "prose.설정중복", re: /법인\s*[→>·]\s*사업장\s*[→>·]\s*부서|(?:엑셀|조직표).*(?:붙여넣기|시작)/, when: ({ id }) => /^(?:structure|orgPropose)\./.test(id), use: "one empty-state sentence and action; the checklist belongs to Home" },
  { rule: "term.이력", re: /변경 내역/, use: "변경 이력" },
  { rule: "term.미배치", re: /소속 지점 미지정/, use: "미배치" },
  { rule: "term.대기", re: /내 차례/, use: "대기" },
  { rule: "term.검색", re: /찾기/, when: ({ id, text }) => /search|jump/i.test(id) || (id === "runtime" && /^(?:사람 )?찾기$/.test(text)), use: "검색 (find-in-page remains 찾기)" },
  { rule: "verb.부여", re: /권한을? (?:줄|주[는고며면지]|줍)/, use: "권한 부여" },
  { rule: "prose.위치", re: /(?:왼쪽|오른쪽|아래|위쪽|상단|하단)(?:의|에 있는|에서|에)?\s*(?:버튼|단추|입력란|메뉴)(?:을|를|에서|로)?|화면 (?:왼쪽|오른쪽|아래|위쪽|상단|하단)에 있습니다/, use: "name the control, not its position" },
  { rule: "prose.각주", re: /\S+/, when: ({ id, text }) => /(?:^|\.)(?:footnote|footerNote)(?:\.|$)/i.test(id) || (/\.foot(?:\.|$)/.test(id) && /(?:합니다|됩니다|있습니다|없습니다)/.test(text)), use: "remove standing footnotes; put definitions behind 이유 보기" },
  { rule: "prose.단축키", re: /(?:⌘|Ctrl|Shift|Enter|Esc|단축키)/, when: ({ id, text }) => !/shortcuts?\./i.test(id) && (/hint|\.keys$/i.test(id) || (id === "runtime" && /(?:로|키|선택|추가|편집|취소)/.test(text))), use: "the ? shortcut sheet" },
  { rule: "prose.설정법령", re: /(?:[가-힣]+법(?:률)?|시행령|규칙)\s*제\s*\d+\s*조|안전성 확보조치 기준/, when: ({ id }) => /^setup\.(?:why|step|rail)\./.test(id), use: "remove law lines from setup steps" },
  { rule: "prose.정책", re: /(?:합니다|됩니다|있습니다|없습니다|않습니다|남습니다|남깁니다)/, when: ({ id }) => /(?:^|\.)policy(?:\.|$)/.test(id) && !/consent|privacy|terms|reason|help|disclosure/i.test(id), use: "put policy definitions behind 이유 보기" },
  { rule: "prose.부제", re: /(?:합니다|됩니다|있습니다|없습니다|않습니다|남습니다|남깁니다|반영됩니다|바뀝니다)/, when: ({ id }) => /\.(?:subtitle|subheading)(?:\.|$)/i.test(id), use: "a short factual subtitle; put explanations behind 이유 보기" },
  { rule: "prose.단계", re: /(?:합니다|됩니다|있습니다|없습니다|않습니다|남습니다|남깁니다|바뀝니다)/, when: ({ id }) => /\.phase\./.test(id), use: "a phase chip; put transition explanations in a dismissible receipt" },
  { rule: "prose.운영시제", re: /운영을 시작하면/, when: ({ id }) => /(?:phase|receipt)\.started\./.test(id), use: "the recorded operating start" },
];
const COMPOSER_TERM_RULES = [
  { rule: "verb.반려", re: /거절/, when: ({ id }) => /\.(?:decline|DECLINED|reject)$/.test(id) || /^supportAccess\.(?:decision\.DENY|state\.DENIED)$/.test(id), use: "반려" },
  { rule: "verb.회수", re: /철회/, when: ({ id }) => /\.(?:withdraw|WITHDRAWN)$/.test(id), use: "회수" },
];
export const TERM_RULES = [
  ...COMPOSER_TERM_RULES,
  { rule: "term.orgEffectiveDate", re: /시행일/, when: ({ id }) => /^(?:orgUnit|orgChange|orgPropose|structure)\./.test(id), use: "적용일" },
  // Routing scope and the LEGAL-owned N-1 exit label are outside person placement.
  { rule: "term.personPlace", re: /지점/, when: ({ id }) => /^(?:person|people|roster|home)\.(?!field\.homeBranch$|scope\.)/.test(id), use: "사업장 · 근무지 · 미배치 (placement owns a person's place)" },
  { rule: "verb.수정", re: /(?<!새로 ?)고[치쳐칠친칩]/, use: "수정 (the recorded act of a dated fact says 변경 or 정정)" },
  { rule: "verb.변경", re: /바[꾸꿔꾼꿨꿉꿀]/, use: "변경 (바뀌다 for a state that changes by itself is fine)" },
  { rule: "verb.이동", re: /옮[기겨긴길깁김]/, use: "이동 (a person is not moved: 발령 · 전보 · 전근 · 전적)" },
  { rule: "verb.선택", re: /(?<![가-힣])(고[르른를릅름]|골라)/, use: "선택" },
  { rule: "verb.추가", re: /만[들든듭듦]/, use: "추가 · 등록 · 생성 · 작성 (by object, see the verb table)" },
  { rule: "verb.삭제", re: /(?<![가-힣])지[우워운웁움울]/, use: "삭제 (a field is 비움)" },
  { rule: "verb.제외", re: /(?<![가-힣])(빼[기고면지는려야서]|[뺀뺍뺄](?![가-힣]))/, use: "제외" },
  { rule: "verb.통합", re: /합[치쳐친칩칠]/, use: "통합 (부서) · 병합 (동일인 기록)" },
  { rule: "verb.입력", re: /적으십시오|적어 ?주십시오|적으면|(?<![가-힣])적(?:지|는|고|습니다)|(?<![가-힣]|붙여 )넣(?:습니다|지|는|고)|(?<![가-힣]|붙여 )(적기|넣기|넣으십시오|넣으면)(?![가-힣])/, use: "입력" },
  { rule: "verb.label", re: /(?<![가-힣])(?:정하고|올립니다)|(?<![가-힣])(정하|끝내|남기|두|잠그|세우|비우|더하|멈추|버리|늘리|되살리|바로잡|올리|보내|담)기(?![가-힣])/, use: "지정·설정 · 종료·완료 · 기록 · 유지 · 잠금 · 수립 · 해제 · 추가 · 중지 · 폐기 · 확장 · 복원 · 정정 · 첨부 · 요청 (verb table)" },
  { rule: "verb.하기", re: /하기(?=\s*($|[·({]))/, use: "a bare noun: 「등록」, not 「등록하기」" },
  { rule: "register.합니다체", re: /(세요|해요|어요|아요|여요|예요|에요|죠|나요|가요|까요|래요|게요)(?=[\s.?)」]*($|·))/, use: "합니다체 (…합니다 · …하십시오 · …합니까?)" },
  { rule: "term.퇴직", re: /퇴사/, use: "퇴직" },
  { rule: "term.인사카드", re: /인사 ?기록 ?카드|인사 ?기록부/, use: "인사카드" },
  { rule: "term.법인", re: /계열사/, use: "법인 (another 법인 of the same tenant)" },
  // 「회사 도메인」 is the sign-in ID's glossary term (decision #33, copy-conventions §8); any other 회사 still fails.
  { rule: "term.회사", re: /회사(?! 도메인)/, use: "법인 · 전체 · 고객 계정 (decision #29) · 회사 도메인 (#33)" },
  { rule: "term.사업장", re: /현장/, use: "사업장" },
  { rule: "term.인사", re: /(?<![A-Za-z])HR(?![A-Za-z])/, use: "인사 · 인사 담당자" },
  // law.go.kr, 2026-10-13: official short titles here are 근로자참여법 and 산재보험법 (agent-rules §13.17).
  { rule: "term.법령명", re: /근기법|(?<![A-Za-z])LSA(?![A-Za-z])/i, use: "근로기준법" },
  { rule: "term.법령명", re: /건보법/, use: "국민건강보험법" },
  { rule: "term.법령명", re: /개보법|(?<![A-Za-z])PIPA(?![A-Za-z])/i, use: "개인정보 보호법" },
  { rule: "term.법령명", re: /근참법/, use: "근로자참여 및 협력증진에 관한 법률" },
  { rule: "term.법령명", re: /고보법/, use: "고용보험법" },
  { rule: "term.법령명", re: /산재법/, use: "산업재해보상보험법" },
  { rule: "term.법령명", re: /(?<![가-힣])고시(?=\s*(?:[§」)]|제?\s*\d+\s*조|기준|준수)|(?:에|의|를|상)(?=\s|$))|(?<![가-힣]\s)(?<![가-힣])고시(?=\s*$)/, use: "개인정보의 안전성 확보조치 기준" },
  { rule: "term.계정", re: /사용자|유저|어드민/, use: "계정 (the sign-in) · 직원 (the person)" },
  { rule: "term.역할", re: /권한 ?그룹|(?<![가-힣])롤(?![가-힣])/, use: "역할" },
  { rule: "term.부여", re: /할당/, use: "부여" },
  { rule: "term.외래어", re: /다운로드|업로드|팝업|테넌트/, use: "내려받기 · 첨부 · 창 · 고객 계정" },
  { rule: "punct.조사", re: /\((을|를|이|가|은|는|으|으로|로|과|와)\)/, use: "{x|을를} josa forms" },
  { rule: "punct.느낌표", re: /!/, use: "no exclamation marks" },
  { rule: "punct.따옴표", re: /'[^'{}\s][^'{}]*'/, use: "「」 for a UI name, “ ” for a value (an ASCII ' is ICU quoting)" },
  ...MATURITY_RULES,
];

export const EN_TERM_RULES = [
  { rule: "term.법령명", re: /\bPIPA\b/i, use: "Personal Information Protection Act" },
  { rule: "term.법령명", re: /\bLSA\b/i, use: "Labor Standards Act" },
];

// entries: [{ id, where, text }]; allow: [{ id, rule, reason }] where id may end in `*` (a prefix).
// Returns the problem lines (empty = pass).
export function checkTerms(entries, allow, rules = TERM_RULES) {
  const allowed = (id, rule) => allow.find((a) => a.rule === rule && (a.id.endsWith("*") ? id.startsWith(a.id.slice(0, -1)) : a.id === id));
  const used = new Set();
  const problems = [];
  for (const entry of entries) {
    const { id, where, text } = entry;
    for (const { rule, re, use, when } of rules) {
      if (when && !when(entry)) continue;
      const m = text.match(re);
      if (!m) continue;
      const a = allowed(id, rule);
      if (a) used.add(a);
      else problems.push(`${where} ${id}: ${rule}: 「${m[0]}」 → ${use}: ${text.slice(0, 80)}`);
    }
  }
  for (const a of allow) if (!used.has(a)) problems.push(`${TERMS_ALLOW}: ${a.id} (${a.rule}) no longer matches; remove it`);
  return problems;
}
const TERMS_ALLOW = "scripts/copy-terms-allow.json";

// 4. Runtime-output check: formatted text must not render written particle alternatives
//    (「이(가)」, 「을(를)」, etc.). josa() and resolveJosa() pick the particle by phonology;
//    rendered copy must never display unresolved fallback particles.
export const RUNTIME_JOSA_RE = /(이\(가\)|가\(이\)|을\(를\)|를\(을\)|은\(는\)|는\(은\)|과\(와\)|와\(과\)|\(으\)로|아\(야\)|야\(아\)|\((?:을|를|이|가|은|는|으|으로|로|과|와)\))/;

export function checkRuntimeOutput(input) {
  const items = Array.isArray(input) ? input : [input];
  const problems = [];
  for (const item of items) {
    const text = typeof item === "string" ? item : (item?.text ?? "");
    const where = typeof item === "object" && item?.where ? `${item.where}: ` : "";
    for (const line of text.split("\n")) {
      const trimmed = line.trim();
      const m = trimmed.match(RUNTIME_JOSA_RE);
      if (m) {
        problems.push(`${where}punct.조사: rendered particle alternative 「${m[0]}」 in: ${trimmed.slice(0, 80)}`);
      }
    }
  }
  return problems;
}

// Locale catalogs include every value, even acronym-only copy; mixed-language files keep only Hangul values unless all.
export function copyEntries(file, text, all = /(^|\/)(ko|en)(\/|\.ts$)/.test(file)) {
  if (file.endsWith(".rs")) {
    const production = text.split(/#\[cfg\(test\)\]\s*mod tests\s*\{/)[0].replace(/^\s*\/\/.*$/gm, "");
    return [...production.matchAll(/"((?:[^"\\]|\\.)*)"/g)].filter((m) => HANGUL.test(m[1])).map((m) => ({ id: file, where: file, text: m[1] }));
  }
  let source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true);
  if (source.parseDiagnostics.length) source = ts.createSourceFile(file, `const catalog = {\n${text}\n}`, ts.ScriptTarget.Latest, true);
  const entries = [];
  const visit = (node) => {
    if (ts.isPropertyAssignment(node) && ts.isStringLiteralLike(node.name) && ts.isStringLiteralLike(node.initializer)) {
      const value = node.initializer.text;
      if (all || HANGUL.test(value)) entries.push({ id: node.name.text, where: file, text: value });
      return;
    }
    if (ts.isStringLiteralLike(node) && HANGUL.test(node.text)) entries.push({ id: file, where: file, text: node.text });
    else ts.forEachChild(node, visit);
  };
  visit(source);
  return entries;
}

// Exact text fingerprints prevent a changed string or another id from borrowing old debt.
export function copyDebt(entries, allow = []) {
  const counts = {}, messages = {};
  for (const entry of entries) {
    const matchingAllow = allow.filter((a) => a.id.endsWith("*") ? entry.id.startsWith(a.id.slice(0, -1)) : a.id === entry.id);
    for (const problem of checkTerms([entry], matchingAllow, TERM_RULES.filter((r) => !COMPOSER_TERM_RULES.includes(r))).filter((p) => !p.endsWith("no longer matches; remove it"))) {
      const rule = problem.split(": ")[1];
      const key = `${entry.where} ${entry.id} ${rule} ${digest(entry.text)}`;
      counts[key] = (counts[key] ?? 0) + 1;
      messages[key] = problem;
    }
  }
  return { counts, messages };
}

// 5. Glossary: a Korean variant, an English variant, or a label that is exactly the Korean term without the English
//    term fails. Variants are literal; a Korean one must start a word (not the tail of a longer one), English ones match as whole
//    words, all-caps acronyms by case. An except id keeps quoted legal wording and fails once it no longer matches.
export const GLOSSARY = JSON.parse(readFileSync(new URL("../packages/i18n/src/catalogs/glossary.json", import.meta.url), "utf8")).terms;
const enWord = (v) => new RegExp(`(?<![A-Za-z])${escape(v)}(?![A-Za-z])`, /^[A-Z]+s?$/.test(v) ? "" : "i");

export function checkGlossary(ko, en, glossary = GLOSSARY) {
  const problems = [], kept = new Set();
  const labels = new Map(en.map(({ id, text }) => [id, text.trim().toLowerCase()]));
  for (const g of glossary) {
    const english = [g.en, g.enShort].filter(Boolean).flatMap((t) => [t, `${t}s`]);
    const koVariants = (g.variants ?? []).map((v) => [v, new RegExp(`(?<!\\p{Script=Hangul})${escape(v)}`, "u")]);
    const enVariants = (g.enVariants ?? []).map((v) => [v, enWord(v)]);
    for (const { id, where, text } of ko) {
      const variant = koVariants.find(([, re]) => re.test(text))?.[0];
      if (variant && Object.hasOwn(g.except ?? {}, id)) kept.add(`${g.ko} ${id}`);
      else if (variant) problems.push(`${where} ${id}: glossary.${g.ko}: 「${variant}」 → ${g.ko}: ${text.slice(0, 80)}`);
      const label = labels.get(id);
      if (g.en && text.trim() === g.ko && label !== undefined && !english.includes(label)) problems.push(`${where} ${id}: glossary.${g.ko}: label 「${g.ko}」 reads “${label}” → ${g.en}`);
    }
    for (const { id, where, text } of en) {
      const variant = enVariants.find(([, re]) => re.test(text))?.[0];
      if (variant) problems.push(`${where} ${id}: glossary.${g.ko}: “${variant}” → ${g.en}: ${text.slice(0, 80)}`);
    }
    for (const id of Object.keys(g.except ?? {})) if (!kept.has(`${g.ko} ${id}`)) problems.push(`glossary.json: ${g.ko} except ${id} no longer matches; remove it`);
  }
  return problems;
}

// Every display string the glossary reads: catalogs, gallery, boot and ops copy, display JSON, and the server's table.
// Import header aliases (a form's `formerly` labels too) and value spellings are input data that keep accepting variants.
export function glossaryEntries(files, read) {
  const ko = [], en = [];
  for (const file of files) {
    const text = read(file);
    let entries;
    if (file.endsWith(".json")) {
      entries = [];
      // `formerly` holds an import form's earlier headers, which are read and never shown.
      const leaf = (value, id) => typeof value === "string" ? entries.push({ id, where: file, text: value })
        : value && typeof value === "object" && Object.entries(value).forEach(([k, v]) => k !== "formerly" && leaf(v, id ? `${id}.${k}` : k));
      leaf(JSON.parse(text), "");
    } else entries = copyEntries(file, text, /^packages\/i18n\/src\/(?:catalogs\/|gallery)/.test(file) && !/(?:\/ko\/|[/-]ko(?:-[\w-]+)?\.ts$)/.test(file));
    // A display JSON keeps its English under an `en` key; its other plain values are codes.
    for (const entry of entries) if (HANGUL.test(entry.text)) ko.push(entry);
    else if (!file.endsWith(".json") || /(?:^|\.)en(?:\.|$)/.test(entry.id)) en.push(entry);
  }
  return { ko, en };
}
const isGlossaryFile = (p) => (/^packages\/i18n\/src\/.*\.(?:ts|json)$/.test(p) && !isTest(p) && !/(?:import-restricted-headers|import-value-spellings|glossary)\.json$/.test(p))
  || p === "apps/web/public/chunk-guard.js" || /(?:^|\/)error_i18n(?:[^/]*\.rs|\/.*\.rs)$/.test(p);

const isCopyFile = (p) => /^packages\/i18n\/src\/(?:catalogs\/(?:ko\/.*|boot(?:-[\w-]+)?\.ts)|gallery[\w-]*\.ts)$/.test(p)
  || p === "apps/web/public/chunk-guard.js" || /(?:^|\/)error_i18n(?:[^/]*\.rs|\/.*\.rs)$/.test(p);

// The same rules read the merge base when seeding; regeneration can never bless newly introduced debt.
function qualityBase() {
  const ref = qualityRef(process.cwd());
  const merged = spawnSync("git", ["merge-base", "HEAD", ref], { encoding: "utf8" });
  if (merged.status !== 0) throw new Error(`cannot resolve quality merge-base between HEAD and ${ref}: ${merged.stderr.trim() || "no common ancestor"}`);
  return merged.stdout.trim();
}

function debtCeiling() {
  const root = process.cwd();
  const git = (...args) => execFileSync("git", args, { encoding: "utf8" }).trim();
  const base = qualityBase();
  const allow = JSON.parse(atBase(root, base, TERMS_ALLOW)).allow;
  const previous = atBase(root, base, MATURITY_BASELINE);
  if (previous !== undefined) return { counts: JSON.parse(previous), allow };
  const files = git("ls-tree", "-r", "--name-only", base).split("\n").filter(isCopyFile);
  const entries = files.flatMap((file) => copyEntries(file, git("show", `${base}:${file}`)));
  return { counts: copyDebt(entries, allow).counts, allow };
}

const walk = (dir, out = []) => {
  for (const name of readdirSync(dir)) {
    if (dir === "backend" && name === "target") continue;
    const p = path.join(dir, name);
    if (statSync(p).isDirectory()) walk(p, out);
    else out.push(p);
  }
  return out;
};

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  process.chdir(path.resolve(path.dirname(fileURLToPath(import.meta.url)), ".."));
  const problems = [];
  const gitBase = qualityBase();
  const hangul = checkRepositoryHangul(gitBase);
  problems.push(...hangul.problems);
  if (process.argv.includes("--report")) {
    console.log(`Hangul lines: ${JSON.stringify(hangul.counts)}`);
    console.log(`Merge-base Hangul lines: ${JSON.stringify(hangul.baseline)}`);
    if (problems.length) { console.error(problems.join("\n")); process.exit(1); }
    process.exit(0);
  }
  const composerFindings = [];
  const catalogs = Object.fromEntries(["ko", "en"].map(locale => [locale, walk(CATALOGS)
    .filter(file => file.endsWith(".ts") && (file.includes(`/${locale}/`) || file.endsWith(`/${locale}.ts`)))
    .flatMap(file => copyEntries(file, readFileSync(file, "utf8")))]));
  const served = existsSync("backend") ? walk("backend").filter(file => file.includes("/src/") && file.endsWith(".rs") && !/(^|[/_])tests?\.rs$/.test(file))
    .map(file => ({ file, text: readFileSync(file, "utf8") })) : [];
  problems.push(...checkRefusalCopy(served, catalogs));
  // schema.d.ts is generated from the backend's OpenAPI doc comments (`npm run gen:api`), never rendered.
  for (const p of ["apps/web/src", "packages/api/src"].flatMap((d) => walk(d))) {
    if (!/\.(tsx?|css)$/.test(p) || isTest(p) || p === "packages/api/src/schema.d.ts") continue;
    const source = readFileSync(p, "utf8");
    composerFindings.push(...checkComposer(p, source));
  }
  // Boot catalogs cover sign-in and shell; only the bootstrap subset ships in the entry.
  const boot = readdirSync(CATALOGS).filter((f) => /^boot(-[\w-]+)?\.ts$/.test(f)).map((f) => `${CATALOGS}/${f}`);
  const ids = [...walk(`${CATALOGS}/ko`), ...boot].flatMap((f) => catalogIds(readFileSync(f, "utf8")));
  const sources = ["apps/web/src", "packages/api/src", "packages/i18n/src"]
    .flatMap((d) => walk(d))
    .filter((p) => /\.tsx?$/.test(p) && !p.endsWith(".d.ts") && !isTest(p) && !p.startsWith(`${CATALOGS}/`))
    .map((p) => readFileSync(p, "utf8"));
  problems.push(...checkUnused(ids, [...sources, ...refusalCodes(served).map(code => JSON.stringify(code))], JSON.parse(readFileSync(BASELINE, "utf8")).unused));
  // The gallery is dev-only but still copy; the crash screen's strings ship outside the catalogs by necessity.
  const tree = [...walk("packages/i18n/src"), ...walk("apps/web/public"), ...(existsSync("backend") ? walk("backend") : [])];
  const copyFiles = tree.filter(isCopyFile);
  // The operator guide is JSON because the published pages are built from it too; its Korean follows the same rules.
  const guide = glossaryEntries(tree.filter((f) => f === `${CATALOGS}/tenant-reference.json`), (f) => readFileSync(f, "utf8")).ko;
  const entries = [...copyFiles.flatMap((f) => copyEntries(f, readFileSync(f, "utf8"))), ...guide];
  composerFindings.push(...copyFiles.flatMap((f) => checkComposer(f, readFileSync(f, "utf8"))));
  const composerAllow = JSON.parse(readFileSync(COMPOSER_ALLOW, "utf8")).allow;
  const previousComposer = atBase(process.cwd(), gitBase, COMPOSER_ALLOW);
  // First adoption seeds only findings already present at the merge base.
  const composerCeiling = previousComposer ? JSON.parse(previousComposer).allow : [...new Set(composerAllow.map((entry) => entry.split(":")[0]))].flatMap((file) => {
    const before = atBase(process.cwd(), gitBase, file);
    return before ? checkComposer(file, before) : [];
  });
  problems.push(...checkComposerAllow(composerFindings, composerAllow, composerCeiling));
  const allow = JSON.parse(readFileSync(TERMS_ALLOW, "utf8")).allow;
  const debt = copyDebt(entries, allow);
  const baseline = existsSync(MATURITY_BASELINE) ? JSON.parse(readFileSync(MATURITY_BASELINE, "utf8")) : {};
  problems.push(...checkTerms(entries, allow).filter((p) => p.endsWith("no longer matches; remove it")));
  const writing = process.argv.includes("--write-baseline");
  const candidate = writing ? debt.counts : baseline;
  try {
    if (Object.keys(candidate).length || allow.length) {
      const ceiling = debtCeiling();
      problems.push(...baselineGrowth(candidate, ceiling.counts));
      // A renamed key keeps its exception (same rule and reason, the old key gone from every catalog, one for one);
      // any other entry not at the merge base is growth.
      const ids = new Set(entries.map((e) => e.id));
      const renamable = ceiling.allow.filter((old) => !ids.has(old.id) && !allow.some((a) => a.id === old.id && a.rule === old.rule));
      for (const a of allow) {
        if (ceiling.allow.some((old) => old.id === a.id && old.rule === a.rule)) continue;
        const i = renamable.findIndex((old) => old.rule === a.rule && old.reason === a.reason);
        if (i >= 0) renamable.splice(i, 1);
        else problems.push(`${TERMS_ALLOW}: ${a.id} (${a.rule}): allow-list must only shrink`);
      }
    }
    if (!writing) problems.push(...ratchet(debt.counts, baseline).map((p) => `${debt.messages[p.split(": now ")[0]] ?? p}; run --write-baseline after clearing debt`));
  } catch (error) { problems.push(`${MATURITY_BASELINE}: ${error.message}`); }
  const enEntries = walk(`${CATALOGS}/en`).flatMap((f) => copyEntries(f, readFileSync(f, "utf8")));
  problems.push(...checkTerms(enEntries, [], EN_TERM_RULES));
  const glossary = glossaryEntries(tree.filter(isGlossaryFile), (f) => readFileSync(f, "utf8"));
  problems.push(...checkGlossary(glossary.ko, glossary.en));
  // Exercise catalog messages as well as all particle pairs, even without output paths.
  const message = "{word|이가} {word|을를} {word|은는} {word|과와} {word|으로로} {word|아야} · {word}이(가) {word}을(를) {word}(으)로";
  const runtimeEntries = [{ id: "runtime", text: message }, ...entries.filter(({ where, text }) => !where.endsWith(".rs") && (/\{\w+\|/.test(text) || RUNTIME_JOSA_RE.test(text)))];
  for (const word of ["HK-0001", "E-000002", "ABC", "abc", "URL", "IBM", "VPN", "Unit", "Hub", "정하늘", "윤바다"]) {
    for (const { id, text } of runtimeEntries) {
      const values = Object.fromEntries([...text.matchAll(/\{(\w+)(?:,\s*(number|plural|selectordinal|date|time)\b)?/g)]
        .map(([, key, numeric]) => [key, numeric ? 2 : word]));
      const rendered = new IntlMessageFormat(applyJosa(text, values), "ko").format(values);
      problems.push(...checkRuntimeOutput({ where: `${id} (${word})`, text: resolveJosa(String(rendered)) }));
    }
  }
  for (const arg of process.argv.slice(2)) {
    if (arg === "--write-baseline") continue;
    try {
      const st = statSync(arg);
      const files = st.isDirectory() ? walk(arg).filter((f) => f.endsWith(".txt")) : [arg];
      for (const f of files) {
        const text = readFileSync(f, "utf8");
        problems.push(...checkRuntimeOutput({ where: f, text }));
        problems.push(...checkTerms(text.split("\n").map((line) => ({ id: "runtime", where: f, text: line.trim() })), []));
      }
    } catch (error) {
      problems.push(`${arg}: cannot check runtime output: ${error.message}`);
    }
  }
  if (problems.length) {
    process.stderr.write(`copy: ${problems.length} problem(s):\n${problems.join("\n")}\n`);
    process.exit(1);
  }
  if (writing) writeFileSync(MATURITY_BASELINE, JSON.stringify(Object.fromEntries(Object.entries(candidate).sort(([a], [b]) => a.localeCompare(b))), null, 2) + "\n");
}
