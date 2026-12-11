// External
import { describe, expect, it } from 'vitest';

// Ours
import { check_built, check_source } from '../../../tools/ui_static_rules';

const rules = (path: string, content: string) => check_source({ path, content, shared_types: new Set(['MachineDefinition']) }).map(item => item.rule);

/** rule, path, failing content, passing content */
const cases: [string, string, string, string][] = [
    ['ts-nocheck', 'a.ts', '// @ts-nocheck', '// checked'],
    ['untyped-any', 'a.ts', 'let a: any;', 'let a: any; // any-exception: library type'],
    ['primeicons', 'a.vue', '<i class="pi pi-check" />', '<IconCheck />'],
    ['network-outside-services', 'stores/a.ts', 'await fetch(url);', 'await services.api.request(options);'],
    ['server-address-wording', 'a.vue', '<label>Server address</label>', '<label>Board</label>'],
    ['duplicate-contract-type', 'a.ts', 'export interface MachineDefinition {', 'export interface MachineRow {'],
    ['store-watcher-assigns', 'stores/a.ts', 'watch(source, () => {\n    total.value = 1;\n});', 'watch(source, () => {\n    save();\n});'],
];

describe('static check rules', () => {
    it.each(cases)('%s fails on its bad fixture and passes the good one', (rule, path, bad, good) => {
        expect(rules(path, bad)).toContain(rule);
        expect(rules(path, good)).toEqual([]);
    });

    it('allows the network in services and marked lines', () => {
        expect(rules('services/a.ts', 'await fetch(url);')).toEqual([]);
        expect(rules('a.ts', 'fetch(url); // static-ok: worker bootstrap')).toEqual([]);
    });

    it('flags an external address in a build and ignores namespaces', () => {
        expect(check_built({ path: 'a.js', content: 'load("https://cdn.example.com/x.js")' })).toHaveLength(1);
        expect(check_built({ path: 'a.js', content: 'ns="http://www.w3.org/2000/svg"' })).toEqual([]);
    });
});
