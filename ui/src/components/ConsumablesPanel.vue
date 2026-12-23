<template>
  <section class="consumables" aria-label="Consumables" data-testid="consumables-panel">
    <h2><IconTool :size="16" /> Wear and use</h2>
    <ul class="consumables__list">
      <li v-for="row in rows" :key="`${row.kind}:${row.id}`" :data-testid="`consumable-${row.id}`">
        <span class="consumables__id">{{ row.id }}</span>
        <span>{{ describe(row) }}</span>
        <span v-if="is_spent(row)" class="consumables__spent">Spent</span>
        <span v-if="row.kind === 'cutter' && row.id.includes(':')">Assembly wear in this session</span>
        <button v-else-if="row.kind === 'cutter'" type="button" :disabled="wear.is_saving" :data-testid="`save-wear-${row.id}`" @click="wear.save(row.id, row.used)">Save wear to the tool library</button>
      </li>
    </ul>
    <p v-if="wear.message" role="status">{{ wear.message }}</p>
  </section>
</template>

<script setup lang="ts">
// External
import { IconTool } from '@tabler/icons-vue';

// Ours
import type { ConsumableView } from '@shared-types/generated';
import { use_tool_wear_store } from '../stores/tool_wear';

defineProps<{ rows: ConsumableView[] }>();
const wear = use_tool_wear_store();

const UNITS: Record<string, string> = { mm3: 'mm³ of aluminium', mm2: 'mm² inked', h: 'h with the beam on' };

/** `12.5 of 100 mm² inked`; very short beam times keep enough digits to be visible. */
function describe(row: ConsumableView): string {
    const digits = row.unit === 'h' ? 3 : 1;
    const limit = row.limit === null ? '' : ` of ${row.limit.toFixed(digits)}`;
    return `${row.used.toFixed(digits)}${limit} ${UNITS[row.unit] ?? row.unit}`;
}

function is_spent(row: ConsumableView): boolean {
    return row.limit !== null && row.used >= row.limit;
}
</script>

<style scoped>
.consumables h2 { display: flex; align-items: center; gap: 0.35rem; margin: 0 0 0.5rem; font-size: 0.95rem; }
.consumables__list { list-style: none; margin: 0; padding: 0; display: grid; gap: 0.35rem; }
.consumables__list li { display: flex; flex-wrap: wrap; gap: 0.5rem; align-items: baseline; }
.consumables__id { font-weight: 600; }
.consumables__spent { color: var(--p-red-500); font-weight: 600; }
</style>
