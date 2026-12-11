// External
import { describe, expect, it } from 'vitest';

// Ours
import { BUILDER_SECTIONS } from '../components/configuration/section_registry';
import definition from '../../../tools/mock_server/fixtures/definition_cartesian_mill.json';

describe('builder section ownership', () => {
    it('gives every member of a definition to exactly one section', () => {
        for (const member of Object.keys(definition).filter(name => name !== 'peripherals')) {
            const owners = BUILDER_SECTIONS.filter(item => item.members.some(name => name === member));
            expect(owners, member).toHaveLength(1);
        }
    });

    it('gives every peripheral kind to at most one section and every section a unique id', () => {
        const kinds = BUILDER_SECTIONS.flatMap(item => item.peripherals);
        expect(new Set(kinds).size).toBe(kinds.length);
        const ids = BUILDER_SECTIONS.map(item => item.section_id);
        expect(new Set(ids).size).toBe(ids.length);
    });
});
