/**
 * The UI's static rules (plan 07 S7.16 step 5), as pure functions over file contents.
 * A line ending in `// static-ok: reason` is exempt from the rule it would break.
 */

/** One broken rule. */
export interface Violation {
    rule: string;
    path: string;
    line: number;
    text: string;
}

interface LineRule {
    rule: string;
    pattern: RegExp;
    /** Whether the rule looks at a file, by its path below `ui/src`. */
    applies: (path: string) => boolean;
}

const outside_services = (path: string): boolean => !path.startsWith('services/') && path !== 'main.ts';

const LINE_RULES: LineRule[] = [
    { rule: 'ts-nocheck', pattern: /@ts-nocheck/, applies: () => true },
    { rule: 'untyped-any', pattern: /(:\s*any\b|\bas any\b|<any>|\bany\[\])(?!.*\/\/ any-exception:)/, applies: () => true },
    { rule: 'primeicons', pattern: /primeicons|\bpi pi-/, applies: () => true },
    { rule: 'network-outside-services', pattern: /\bfetch\(|new WebSocket\(|XMLHttpRequest|['"`]\/api\/v1/, applies: outside_services },
    { rule: 'server-address-wording', pattern: /smoothie-server|server address|bench-target/i, applies: () => true },
];

/** A store watcher that assigns state: derived state belongs in `computed`. */
function watcher_violations(path: string, content: string): Violation[] {
    if (!path.startsWith('stores/')) return [];
    const found: Violation[] = [];
    for (const match of content.matchAll(/\bwatch(?:Effect)?\(/g)) {
        let depth = 0;
        let end = match.index + match[0].length - 1;
        for (; end < content.length; end += 1) {
            if (content[end] === '(') depth += 1;
            if (content[end] === ')' && --depth === 0) break;
        }
        const call = content.slice(match.index, end + 1);
        const line = content.slice(0, match.index).split('\n').length;
        const before = content.split('\n').slice(Math.max(line - 2, 0), line).join('\n');
        if (/\.value\s*=[^=]/.test(call) && !before.includes('static-ok:')) {
            found.push({ rule: 'store-watcher-assigns', path, line, text: call.split('\n')[0] ?? '' });
        }
    }
    return found;
}

/** The violations of one source file; `shared_types` are the names of the generated contract types. */
export function check_source(parameters: { path: string; content: string; shared_types: ReadonlySet<string> }): Violation[] {
    const { path, content, shared_types } = parameters;
    const found: Violation[] = watcher_violations(path, content);
    content.split('\n').forEach((text, index) => {
        if (text.includes('// static-ok:')) return;
        for (const rule of LINE_RULES) {
            if (rule.applies(path) && rule.pattern.test(text)) found.push({ rule: rule.rule, path, line: index + 1, text: text.trim() });
        }
        const declared = /^export (?:interface|type) ([A-Z]\w*)\b(?!.*\bfrom\b)/.exec(text)?.[1];
        if (declared && shared_types.has(declared)) found.push({ rule: 'duplicate-contract-type', path, line: index + 1, text: text.trim() });
    });
    return found;
}

/** Addresses that are identifiers or documentation links inside libraries, never fetched. */
const INERT_URL = /^https?:\/\/(www\.w3\.org|vuejs\.org|vuejs\.github\.io|router\.vuejs\.org|pinia\.vuejs\.org|primevue\.org|github\.com|dexie\.org|tinyurl\.com|bit\.ly|stackoverflow\.com|developer\.mozilla\.org|jcgt\.org|en\.wikipedia\.org|127\.0\.0\.1|localhost)([/?#:]|$)/;

/** External addresses in a built file. */
export function check_built(parameters: { path: string; content: string }): Violation[] {
    const { path, content } = parameters;
    return [...content.matchAll(/https?:\/\/[\w.-]+\.[a-z]{2,}[^\s"'`)<>\\]*/gi)]
        .filter(match => !INERT_URL.test(match[0]))
        .map(match => ({ rule: 'external-url', path, line: content.slice(0, match.index).split('\n').length, text: match[0] }));
}
