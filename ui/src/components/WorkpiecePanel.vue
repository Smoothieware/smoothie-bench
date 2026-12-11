<template>
  <section class="wp" aria-label="Workpiece" data-testid="workpiece-panel">
    <h2><IconBox :size="16" /> Workpiece</h2>
    <template v-if="summary !== null">
      <p class="wp__name" data-testid="workpiece-name">{{ summary.name || summary.id }} <span class="wp__muted">({{ summary.id }})</span></p>
      <ul class="wp__status" data-testid="workpiece-status">
        <li data-testid="wp-volume">Volume {{ format_volume(summary.volume_mm3) }}</li>
        <li data-testid="wp-removed">Removed {{ format_volume(summary.removed_mm3) }}</li>
        <li data-testid="wp-version">Version {{ summary.version }}, epoch {{ summary.epoch }}</li>
        <li data-testid="wp-tiles">{{ summary.tile_count_allocated }} tiles, {{ format_bytes(summary.memory_bytes) }}</li>
        <li class="wp__muted">Pitch {{ summary.full_pitch_mm }} mm, {{ summary.mode }}, {{ summary.materials_present.join(', ') || 'no material' }}</li>
      </ul>
      <ul v-if="summary.notes.length > 0" class="wp__notes"><li v-for="note in summary.notes" :key="note">{{ note }}</li></ul>
      <div class="wp__actions">
        <Button size="small" severity="secondary" :disabled="is_busy" data-testid="wp-reset" @click="emit('reset')">
          <IconRefresh :size="14" /> Reset
        </Button>
        <template v-if="is_confirming_delete">
          <Button size="small" severity="danger" :disabled="is_busy" data-testid="wp-delete-confirm" @click="confirm_delete">Confirm delete</Button>
          <Button size="small" severity="secondary" text @click="is_confirming_delete = false">Cancel</Button>
        </template>
        <Button v-else size="small" severity="danger" outlined :disabled="is_busy" data-testid="wp-delete" @click="is_confirming_delete = true">
          <IconTrash :size="14" /> Delete
        </Button>
      </div>
      <details class="wp__piece">
        <summary>Remove a cut-out piece</summary>
        <p class="wp__muted">A point inside the piece, workpiece frame, mm.</p>
        <div class="wp__seed">
          <label v-for="(axis, index) in AXES" :key="axis">{{ axis }}
            <input v-model.number="seed[index]" type="number" step="0.1" :data-testid="`wp-seed-${axis}`">
          </label>
          <Button size="small" severity="secondary" label="Remove piece" :disabled="is_busy || !is_seed_complete" data-testid="wp-remove-body" @click="remove_piece" />
        </div>
      </details>
      <div class="wp__exports" data-testid="wp-exports">
        <IconDownload :size="14" />
        <a v-for="link in export_links" :key="link.format" :href="link.url ?? undefined" download :data-testid="`export-${link.format}`">{{ link.label }}</a>
      </div>
    </template>
    <p v-else class="wp__muted" data-testid="wp-none">No stock yet.</p>
    <Button v-if="summary === null" size="small" :disabled="is_busy" data-testid="wp-new" @click="is_dialog_open = true">
      <IconPlus :size="14" /> New stock
    </Button>
    <p v-if="problem !== null" class="wp__error" role="alert" data-testid="wp-problem">{{ problem.message }}</p>
    <StockDialog
      v-model:visible="is_dialog_open"
      :initial="initial_stock"
      :estimate="estimate"
      :is_estimating="is_estimating"
      :is_busy="is_busy"
      :problem="problem"
      @draft="(create, mesh) => emit('draft', create, mesh)"
      @submit="submit"
    />
  </section>
</template>

<script setup lang="ts">
// External
import { IconBox, IconDownload, IconPlus, IconRefresh, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, ref } from 'vue';

// Ours
import type { WorkpieceCreate, WorkpieceSummary } from '@shared-types/generated';
import { format_bytes, format_volume } from '../format/stock_form';
import type { ExportFormat, WorkpieceEstimate } from '../services/WorkpieceService';
import type { WorkpieceProblem } from '../stores/workpiece';
import StockDialog from './StockDialog.vue';

/** Inputs. */
interface Props {
    /** The live workpiece, or null. */
    summary: WorkpieceSummary | null;
    /** Stock the machine's design proposes for its first workpiece. */
    initial_stock?: WorkpieceCreate | null;
    /** Latest memory estimate of the dialog's draft. */
    estimate: WorkpieceEstimate | null;
    /** An estimate request is running. */
    is_estimating: boolean;
    /** A command is running. */
    is_busy: boolean;
    /** Last problem. */
    problem: WorkpieceProblem | null;
    /** Download URL per export format (empty without a workpiece). */
    export_urls: Record<ExportFormat, string | null>;
}

const props = defineProps<Props>();

const emit = defineEmits<{
    /** Create the stock. */
    create: [body: WorkpieceCreate, mesh: File | null];
    /** Reset the stock. */
    reset: [];
    /** Delete the stock. */
    remove: [];
    /** Take the loose piece around a point out of the stock. */
    remove_body: [seed_mm: [number, number, number]];
    /** A valid draft of the dialog settled (for the estimate). */
    draft: [body: WorkpieceCreate, mesh: File | null];
}>();

const is_dialog_open = ref(false);
const is_confirming_delete = ref(false);
const AXES = ['x', 'y', 'z'] as const;
const seed = ref<(number | string)[]>(['', '', '']);
const is_seed_complete = computed(() => seed.value.every(value => typeof value === 'number' && Number.isFinite(value)));

/** Sends the removal of the piece around the entered point. */
function remove_piece(): void {
    const [x, y, z] = seed.value;
    if (typeof x === 'number' && typeof y === 'number' && typeof z === 'number') emit('remove_body', [x, y, z]);
}

const export_links = computed(() => (['stl', 'sbwp', 'heightmap_png'] as const)
    .map(format => ({
        format,
        url: props.export_urls[format],
        label: format === 'stl' ? 'STL' : format === 'sbwp' ? 'SBWP' : 'Heightmap PNG',
    }))
    .filter(link => link.url !== null));

/** Sends the create request and closes the dialog. */
function submit(body: WorkpieceCreate, mesh: File | null): void {
    emit('create', body, mesh);
    is_dialog_open.value = false;
}

/** Sends the delete request. */
function confirm_delete(): void {
    is_confirming_delete.value = false;
    emit('remove');
}
</script>

<style scoped>
.wp h2 { display: flex; align-items: center; gap: 0.35rem; margin: 0 0 0.5rem; font-size: 0.95rem; }
.wp__name { margin: 0 0 0.35rem; font-size: 0.9rem; }
.wp__status, .wp__notes { list-style: none; margin: 0 0 0.5rem; padding: 0; font-size: 0.85rem; display: grid; gap: 0.2rem; }
.wp__notes { color: #f5c36b; font-size: 0.8rem; }
.wp__muted { color: #9aa3ad; font-size: 0.85rem; }
.wp__actions { display: flex; flex-wrap: wrap; gap: 0.4rem; margin-bottom: 0.5rem; }
.wp__piece { font-size: 0.8rem; margin-bottom: 0.5rem; }
.wp__seed { display: flex; flex-wrap: wrap; gap: 0.4rem; align-items: center; }
.wp__seed input { width: 5rem; }
.wp__exports { display: flex; align-items: center; gap: 0.6rem; font-size: 0.8rem; }
.wp__exports a { color: #8ab4ff; }
.wp__error { color: #ffb4a8; font-size: 0.8rem; }
</style>
