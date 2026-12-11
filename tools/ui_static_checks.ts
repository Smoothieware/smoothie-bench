/**
 * Runs the UI's static rules. Usage: bun tools/ui_static_checks.ts [--dist <built ui folder>]
 * Prints one JSON line per violation and a summary; exits 1 when anything is broken.
 */
import { readdirSync, readFileSync } from 'node:fs';

import { check_built, check_source } from './ui_static_rules';
import type { Violation } from './ui_static_rules';

const root = new URL('..', import.meta.url).pathname;

function files(directory: string, suffix: RegExp): string[] {
    return (readdirSync(directory, { recursive: true }) as string[]).filter(name => suffix.test(name)).sort();
}

const shared_types = new Set(files(`${root}shared-types/generated`, /\.ts$/).map(name => name.slice(0, -3)));
const source = `${root}ui/src`;
// Tests hold broken examples on purpose.
const checked = files(source, /\.(ts|vue)$/).filter(name => !name.startsWith('test/'));
const violations: Violation[] = checked.flatMap(path => check_source({ path, content: readFileSync(`${source}/${path}`, 'utf8'), shared_types }));
const at = process.argv.indexOf('--dist');
const dist = at < 0 ? null : process.argv[at + 1];
const built = dist ? files(dist, /\.(js|css|html)$/) : [];
for (const path of built) violations.push(...check_built({ path, content: readFileSync(`${dist}/${path}`, 'utf8') }));
for (const violation of violations) console.log(JSON.stringify({ type: 'error', ...violation }));
console.log(JSON.stringify({ type: 'summary', sources: checked.length, built: built.length, violations: violations.length }));
process.exit(violations.length === 0 && checked.length > 0 ? 0 : 1);
