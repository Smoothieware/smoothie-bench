<template>
  <div class="material-step">
    <p>Optional: the stock offered the first time this machine needs a workpiece. Place it with the origin fields, in the table's part frame.</p>
    <label class="material-step__tool">Cutter in the spindle at the start
      <select class="p-inputtext p-component" data-testid="starting-tool" :value="starting_tool ?? ''" @change="choose_tool">
        <option value="">Automatic (6 mm, else 3 mm end mill)</option>
        <option v-for="row in cutters" :key="row.tool.id" :value="row.tool.id">{{ row.tool.description || row.tool.id }}</option>
      </select>
    </label>
    <p v-if="model" data-testid="material-saved">
      Saved: {{ model.shape.kind }} of {{ model.material }} at {{ model.pitch_mm }} mm pitch.
      <button type="button" class="p-button p-button-text p-button-sm" data-testid="material-clear" @click="emit('save', undefined)">Remove</button>
    </p>
    <p v-if="refusal" role="alert">{{ refusal }}</p>
    <StockForm :initial="model" :estimate="estimate" :is_estimating="is_estimating" :is_busy="false" :problem="null"
      submit_label="Use as first workpiece" hide_cancel @draft="ask_estimate" @submit="keep" />
  </div>
</template>

<script setup lang="ts">
// External
import { onMounted, ref } from 'vue';

// Ours
import type { LibraryTool, WorkpieceCreate } from '@shared-types/generated';
import { use_services } from '../../../services';
import type { WorkpieceEstimate } from '../../../services/WorkpieceService';
import StockForm from '../../StockForm.vue';

defineProps<{ model: WorkpieceCreate | undefined; starting_tool: string | undefined }>();
const emit = defineEmits<{ save: [create: WorkpieceCreate | undefined]; tool: [id: string | undefined] }>();
const services = use_services();
const estimate = ref<WorkpieceEstimate | null>(null);
const is_estimating = ref(false);
const refusal = ref('');
let latest = 0;
const cutters = ref<LibraryTool[]>([]);

/** Offers the built-in cutters; the evaluation refuses one that does not fit the collet. */
onMounted(async () => {
    const listed = await services.library.tools();
    if (listed.is_ok) cutters.value = listed.value.items.filter(row => row.is_builtin && row.tool.shank_diameter_mm !== null);
});

/** Stores the choice; the empty option returns to the automatic cutter. */
function choose_tool(event: Event): void {
    if (event.target instanceof HTMLSelectElement) emit('tool', event.target.value || undefined);
}

/** Shows the memory cost of the draft; an older answer never replaces a newer one. */
async function ask_estimate(create: WorkpieceCreate, mesh: File | null): Promise<void> {
    const request = ++latest;
    is_estimating.value = true;
    const answer = await services.workpieces.estimate(create, undefined, mesh);
    if (request !== latest) return;
    estimate.value = answer.is_ok ? answer.value : null;
    is_estimating.value = false;
}

/** Stores the stock with the design; file stock cannot be stored there. */
function keep(create: WorkpieceCreate, mesh: File | null): void {
    refusal.value = mesh === null ? '' : 'Stock from a file cannot be saved with a design; add it on the Simulation page.';
    if (mesh === null) emit('save', create);
}
</script>

<style scoped>
.material-step { display: grid; gap: .75rem; }
.material-step p { margin: 0; }
.material-step__tool { display: grid; gap: .35rem; }
</style>
