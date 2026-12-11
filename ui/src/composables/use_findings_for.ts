// External
import { computed } from 'vue';
import type { ComputedRef } from 'vue';

// Ours
import type { DefinitionFinding } from '@shared-types/generated';
import { findings_for_path } from '../stores/definition_findings';
import { use_definition_editor_store } from '../stores/definition_editor';

/** The check's findings about the value at a path of the definition, or anything inside it. */
export function use_findings_for(path: () => string): ComputedRef<DefinitionFinding[]> {
    const editor = use_definition_editor_store();
    return computed(() => findings_for_path({ report: editor.report, path: path() }));
}
