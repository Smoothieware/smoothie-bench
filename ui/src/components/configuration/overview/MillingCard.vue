<template>
  <fieldset class="milling" data-testid="milling-card" data-field-path="/milling">
    <legend>Milling</legend>
    <label class="milling__row">
      <input type="checkbox" :checked="options.crash_policy === 'pause'" :disabled="!editor.is_editable" data-testid="milling-pause" @change="set_pause">
      Pause the simulation on a collision
    </label>
    <label class="milling__row">Life of cutters without their own, mm³ of aluminium
      <input type="number" min="1" :value="options.tool_life_mm3 ?? ''" :disabled="!editor.is_editable" placeholder="never wears" data-testid="milling-life" @change="set_life">
    </label>
  </fieldset>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import type { MillingOptions } from '@shared-types/generated';
import { use_definition_editor_store } from '../../../stores/definition_editor';

const editor = use_definition_editor_store();
const options = computed<MillingOptions>(() => editor.definition?.milling ?? { crash_policy: 'continue' });

/** Writes the whole table as one undo step: it may not exist yet. */
function commit(next: MillingOptions): void {
    editor.edit([{ op: 'set', path: '/milling', value: next }]);
}

function set_pause(event: Event): void {
    commit({ ...options.value, crash_policy: (event.target as HTMLInputElement).checked ? 'pause' : 'continue' });
}

/** An empty field removes the default life. */
function set_life(event: Event): void {
    const text = (event.target as HTMLInputElement).value.trim();
    const next: MillingOptions = { crash_policy: options.value.crash_policy };
    if (text !== '') next.tool_life_mm3 = Number(text);
    commit(next);
}
</script>

<style scoped>
.milling { display: flex; flex-direction: column; gap: 0.4rem; border: 1px solid var(--p-content-border-color); border-radius: 6px; }
.milling__row { display: flex; flex-wrap: wrap; gap: 0.5rem; align-items: center; }
</style>
