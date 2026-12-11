<template>
  <section class="guided-merge" aria-labelledby="guided-merge-label">
    <h3 id="guided-merge-label">Expert edits</h3>
    <p v-if="loading" role="status">Comparing saved expert edits…</p>
    <div v-else-if="error">
      <p role="alert">{{ error.message }}</p>
      <template v-if="error.code === 'stale_revision'">
        <p>Reloading starts a draft from the current revision.</p>
        <Button size="small" outlined label="Reload saved revision" :disabled="disabled" @click="emit('reload')" />
      </template>
      <Button v-else size="small" outlined label="Retry comparison" :disabled="disabled" @click="emit('review')" />
    </div>
    <p v-if="fields?.length === 0" role="status">No expert fields differ from the wizard output.</p>
    <ul v-else-if="fields">
      <li v-for="(field, index) in fields" :key="field.path">
        <code :id="`guided-merge-path-${index}`">{{ field.path }}</code>
        <div>Saved value <code>{{ field.saved_value ?? 'Absent' }}</code></div>
        <div v-if="field.can_use_wizard">Wizard value <code>{{ field.wizard_value ?? 'Absent' }}</code></div>
        <label v-if="field.can_use_wizard">
          <input type="checkbox" :aria-describedby="`guided-merge-path-${index}`"
            :checked="choices.includes(field.path)" :disabled="disabled" @change="choose(field.path, $event)">
          Use wizard value
        </label>
        <span v-if="field.can_use_wizard && !choices.includes(field.path)" class="guided-merge__state">Keeping saved value</span>
        <div v-else-if="!field.can_use_wizard">Kept outside the wizard.</div>
      </li>
    </ul>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';

// Ours
import type { DesignMergeField } from '@shared-types/generated';
import type { ServiceError } from '../../services/result';

defineProps<{ fields: DesignMergeField[] | null; choices: string[]; error: ServiceError | null; loading: boolean; disabled: boolean }>();
const emit = defineEmits<{ review: []; reload: []; choose: [path: string, use_wizard: boolean] }>();

/** Keeps the expert value unless the replacement is checked. */
function choose(path: string, event: Event): void {
    if (event.target instanceof HTMLInputElement) emit('choose', path, event.target.checked);
}
</script>

<style scoped>
.guided-merge { margin-top: 1rem; }
.guided-merge h3 { font-size: .95rem; margin-bottom: .45rem; }
.guided-merge ul { padding: 0; list-style: none; display: grid; gap: .55rem; }
.guided-merge li { border: 1px solid var(--p-content-border-color); padding: .5rem; border-radius: .35rem; }
.guided-merge code { overflow-wrap: anywhere; }
.guided-merge__state { color: var(--p-text-muted-color); margin-inline-start: .55rem; }
</style>
