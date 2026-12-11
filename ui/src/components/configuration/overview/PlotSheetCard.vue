<template>
  <fieldset class="sheet" data-testid="sheet-card" data-field-path="/plot_sheet">
    <legend>Plotter sheet</legend>
    <label class="sheet__row">
      <input type="checkbox" :checked="sheet !== undefined" :disabled="!editor.is_editable" data-testid="sheet-own" @change="set_own">
      The sheet is not the whole top of the workpiece
    </label>
    <div v-if="sheet" class="sheet__row">
      <label v-for="field in FIELDS" :key="field.label">{{ field.label }}
        <input type="number" :value="field.read(sheet) ?? ''" :disabled="!editor.is_editable" :data-testid="field.testid" @change="set(field, $event)">
      </label>
    </div>
  </fieldset>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import type { PlotSheet } from '@shared-types/generated';
import { use_definition_editor_store } from '../../../stores/definition_editor';

interface SheetField {
    label: string;
    testid: string;
    read: (sheet: PlotSheet) => number | undefined;
    write: (sheet: PlotSheet, value: number | null) => PlotSheet;
}

const FIELDS: SheetField[] = [
    { label: 'Corner X, mm', testid: 'sheet-x', read: s => s.origin_mm[0], write: (s, v) => ({ ...s, origin_mm: [v ?? 0, s.origin_mm[1]] }) },
    { label: 'Corner Y, mm', testid: 'sheet-y', read: s => s.origin_mm[1], write: (s, v) => ({ ...s, origin_mm: [s.origin_mm[0], v ?? 0] }) },
    { label: 'Width, mm', testid: 'sheet-width', read: s => s.size_mm[0], write: (s, v) => ({ ...s, size_mm: [v ?? 0, s.size_mm[1]] }) },
    { label: 'Depth, mm', testid: 'sheet-depth', read: s => s.size_mm[1], write: (s, v) => ({ ...s, size_mm: [s.size_mm[0], v ?? 0] }) },
    {
        label: 'Paper tears above, mm/s', testid: 'sheet-tear', read: s => s.max_feed_mm_s,
        write: (s, v) => ({ origin_mm: s.origin_mm, size_mm: s.size_mm, ...(v === null ? {} : { max_feed_mm_s: v }) }),
    },
];

const editor = use_definition_editor_store();
const sheet = computed(() => editor.definition?.plot_sheet);

/** Adds an A4 sheet at the part origin, or removes the sheet. */
function set_own(event: Event): void {
    const own = (event.target as HTMLInputElement).checked;
    editor.edit([own ? { op: 'set', path: '/plot_sheet', value: { origin_mm: [0, 0], size_mm: [297, 210] } } : { op: 'remove', path: '/plot_sheet' }]);
}

function set(field: SheetField, event: Event): void {
    if (!sheet.value) return;
    const text = (event.target as HTMLInputElement).value.trim();
    editor.edit([{ op: 'set', path: '/plot_sheet', value: field.write(sheet.value, text === '' ? null : Number(text)) }]);
}
</script>

<style scoped>
.sheet { display: flex; flex-direction: column; gap: 0.4rem; border: 1px solid var(--p-content-border-color); border-radius: 6px; }
.sheet__row { display: flex; flex-wrap: wrap; gap: 0.5rem; align-items: center; }
</style>
