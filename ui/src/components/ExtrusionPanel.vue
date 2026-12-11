<template>
  <section class="extrusion" aria-label="Extrusion" data-testid="extrusion-panel">
    <h2><IconPrinter :size="16" /> Extrusion</h2>
    <ul class="extrusion__list">
      <li v-for="row in extruders" :key="row.id" class="extrusion__row" :data-testid="`extruder-${row.id}`">
        <div class="extrusion__head">
          <span class="extrusion__id">{{ row.id }}</span>
          <span class="extrusion__muted">{{ row.material }}</span>
          <span v-if="row.is_runout" class="extrusion__tag extrusion__tag--out" data-testid="extruder-runout">
            <IconAlertTriangle :size="12" /> Run out
          </span>
          <span v-else-if="row.is_low" class="extrusion__tag extrusion__tag--low" data-testid="extruder-low">Low</span>
        </div>
        <div
          class="extrusion__gauge"
          role="meter"
          :aria-valuenow="Math.round(row.remaining_percent)"
          aria-valuemin="0"
          aria-valuemax="100"
          :aria-label="`Filament left on ${row.id}`"
        >
          <span
            :class="['extrusion__fill', { 'extrusion__fill--low': row.is_low || row.is_runout }]"
            :style="{ width: `${row.remaining_percent}%` }"
          />
        </div>
        <div class="extrusion__facts">
          <span data-testid="extruder-remaining"><IconRuler :size="13" /> {{ format_length_m(row.remaining_mm) }} left, {{ row.remaining_g.toFixed(0) }} g</span>
          <span><IconTemperature :size="13" /> {{ format_temperature(row.hotend_c) }}</span>
          <span>Bed {{ format_temperature(row.bed_c) }}</span>
          <span data-testid="extruder-layer">Layer {{ row.layer_height_mm === null ? '—' : `${row.layer_height_mm.toFixed(2)} mm` }}</span>
          <span>{{ row.beads }} beads, {{ row.used_mm.toFixed(1) }} mm fed</span>
          <span v-if="row.deposit_ratio_percent !== null" data-testid="extruder-deposit">
            Deposited {{ row.deposit_ratio_percent.toFixed(1) }}% of commanded
          </span>
        </div>
        <div>
          <Button
            size="small"
            text
            :disabled="!can_command"
            :data-testid="`spool-replace-${row.id}`"
            @click="emit('replace_spool', row.id)"
          >
            <IconRefresh :size="14" /> New spool
          </Button>
        </div>
      </li>
    </ul>
    <div v-if="can_layer_view" class="extrusion__layers">
      <div class="extrusion__layer-row">
        <label class="extrusion__muted" for="layer-view">Layer view</label>
        <ToggleSwitch
          input-id="layer-view"
          :model-value="layer_view_mm !== null"
          data-testid="layer-view-toggle"
          @update:model-value="(on: boolean) => emit('set_layer_view', on ? top_mm : null)"
        />
        <span v-if="layer_view_mm !== null" data-testid="layer-view-height">{{ layer_view_mm.toFixed(2) }} mm</span>
      </div>
      <div v-if="layer_view_mm !== null" class="extrusion__layer-row">
        <Button size="small" text aria-label="One layer down" data-testid="layer-down" @click="step(-1)">
          <IconChevronDown :size="14" />
        </Button>
        <input
          class="extrusion__range"
          type="range"
          aria-label="Layer view height"
          :min="bottom_mm"
          :max="top_mm"
          :step="layer_step_mm"
          :value="layer_view_mm"
          data-testid="layer-view-range"
          @input="on_range"
        >
        <Button size="small" text aria-label="One layer up" data-testid="layer-up" @click="step(1)">
          <IconChevronUp :size="14" />
        </Button>
      </div>
    </div>
  </section>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconChevronDown, IconChevronUp, IconPrinter, IconRefresh, IconRuler, IconTemperature } from '@tabler/icons-vue';
import Button from 'primevue/button';
import ToggleSwitch from 'primevue/toggleswitch';
import { computed } from 'vue';

// Ours
import { format_temperature } from '../format/format';
import type { ExtruderRow } from '../stores/extrusion';

/** Inputs. */
interface Props {
    /** Extruders of the latest snapshot. */
    extruders: ExtruderRow[];
    /** Layer view height, part frame mm (`null`: off). */
    layer_view_mm: number | null;
    /** Workpiece Z range in the part frame, mm (`null` without a workpiece). */
    z_range_mm: [number, number] | null;
    /** A session command can be sent now. */
    can_command: boolean;
}

const props = defineProps<Props>();
const emit = defineEmits<{
    set_layer_view: [height_mm: number | null];
    replace_spool: [extruder_id: string];
}>();

const can_layer_view = computed(() => props.z_range_mm !== null);
const bottom_mm = computed(() => props.z_range_mm?.[0] ?? 0);
const top_mm = computed(() => props.z_range_mm?.[1] ?? 0);
/** One layer: the extruders' last layer height, else 0.2 mm. */
const layer_step_mm = computed(() => props.extruders.find(row => row.layer_height_mm !== null)?.layer_height_mm ?? 0.2);

/** Filament length in metres (spools hold hundreds of metres). */
function format_length_m(mm: number): string {
    return `${(mm / 1000).toFixed(2)} m`;
}

/** Moves the layer view `layers` layers up or down, within the workpiece. */
function step(layers: number): void {
    const current = props.layer_view_mm ?? top_mm.value;
    const next = Math.min(top_mm.value, Math.max(bottom_mm.value, current + layers * layer_step_mm.value));
    emit('set_layer_view', next);
}

/** Range input: the new height. */
function on_range(event: Event): void {
    const value = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(value)) {
        emit('set_layer_view', value);
    }
}
</script>

<style scoped>
.extrusion h2 { display: flex; align-items: center; gap: 0.35rem; margin: 0 0 0.5rem; font-size: 0.95rem; }
.extrusion__list { list-style: none; margin: 0; padding: 0; display: grid; gap: 0.6rem; font-size: 0.85rem; }
.extrusion__row { display: grid; gap: 0.3rem; }
.extrusion__head { display: flex; align-items: center; gap: 0.4rem; }
.extrusion__id { font-weight: 600; }
.extrusion__muted { color: #9aa3ad; }
.extrusion__tag { display: inline-flex; align-items: center; gap: 0.2rem; padding: 0 0.35rem; border-radius: 0.6rem; font-size: 0.75rem; }
.extrusion__tag--out { background: #4a1f1c; color: #ff9d90; }
.extrusion__tag--low { background: #4a3a14; color: #ffd27a; }
.extrusion__gauge { height: 0.45rem; border-radius: 0.25rem; background: #2a2f36; overflow: hidden; }
.extrusion__fill { display: block; height: 100%; background: #7ddc8b; }
.extrusion__fill--low { background: #ff8a65; }
.extrusion__facts { display: flex; flex-wrap: wrap; gap: 0.25rem 0.75rem; color: #c9d1d9; }
.extrusion__facts span { display: inline-flex; align-items: center; gap: 0.2rem; }
.extrusion__layers { margin-top: 0.6rem; display: grid; gap: 0.35rem; font-size: 0.85rem; }
.extrusion__layer-row { display: flex; align-items: center; gap: 0.5rem; }
.extrusion__range { flex: 1; accent-color: #7ddc8b; }
</style>
