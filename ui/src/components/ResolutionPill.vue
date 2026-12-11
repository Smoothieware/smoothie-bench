<template>
  <div class="res-pill">
    <button
      type="button"
      class="res-pill__button"
      :aria-label="`Resolution: ${mode_label}, ${memory_text}. Open resolution settings`"
      aria-haspopup="dialog"
      data-testid="resolution-pill"
      @click="toggle"
    >
      <IconGridDots :size="16" />
      <span data-testid="resolution-mode">{{ mode_label }}</span>
      <span class="res-pill__memory" data-testid="resolution-memory">{{ memory_text }}</span>
      <span v-if="refine_queue > 0" class="res-pill__queue" data-testid="resolution-queue">
        <IconLoader2 :size="14" /> {{ refine_queue }}
      </span>
      <span v-if="flow_state !== 'running'" :class="['res-pill__flow', `res-pill__flow--${flow_state}`]" data-testid="resolution-flow">
        {{ flow_state === 'held' ? 'Held' : 'Slowed' }}
      </span>
    </button>
    <Popover ref="popover" style="width: min(24rem, calc(100vw - 1rem))">
      <div class="res-pop" role="dialog" aria-label="Resolution settings" data-testid="resolution-popover">
        <div class="res-pop__row">
          <span class="res-pop__label">Mode</span>
          <SelectButton
            :model-value="mode"
            :options="mode_options"
            option-label="label"
            option-value="value"
            :allow-empty="false"
            aria-label="Resolution mode"
            data-testid="resolution-mode-select"
            @update:model-value="(value: ResolutionMode) => emit('set_mode', value)"
          />
        </div>
        <div class="res-pop__row">
          <span class="res-pop__label">Quality</span>
          <SelectButton
            :model-value="quality"
            :options="quality_options"
            option-label="label"
            option-value="value"
            :allow-empty="false"
            aria-label="Display quality"
            data-testid="resolution-quality-select"
            @update:model-value="(value: QualityPreset) => emit('set_quality', value)"
          />
        </div>
        <div class="res-pop__row">
          <label class="res-pop__label" for="res-budget">Memory budget (MB)</label>
          <InputNumber
            input-id="res-budget"
            :model-value="memory_budget_mb"
            :min="0"
            :max="65536"
            :step="64"
            show-buttons
            data-testid="resolution-budget"
            @update:model-value="(value: number | null) => emit('set_budget', value ?? 0)"
          />
          <span v-if="saving" class="res-pop__saving" data-testid="resolution-saving">saving…</span>
        </div>
        <div class="res-pop__row">
          <label class="res-pop__label" for="res-map">Resolution map</label>
          <ToggleSwitch
            input-id="res-map"
            :model-value="show_resolution_map"
            data-testid="resolution-map-toggle"
            @update:model-value="(value: boolean) => emit('set_show_map', value)"
          />
        </div>
        <div class="res-pop__row">
          <span class="res-pop__label">Workpiece pitch</span>
          <span data-testid="resolution-pitch">{{ pitch_mm === null ? '—' : `${pitch_mm} mm` }}</span>
          <Button size="small" severity="secondary" data-testid="resolution-resample" @click="emit('resample')">Change…</Button>
        </div>
        <div class="res-pop__hist" aria-label="Cells per level" data-testid="resolution-histogram">
          <div v-for="bar in histogram" :key="bar.level" class="res-pop__bar">
            <span>L{{ bar.level }}</span>
            <span class="res-pop__fill" :style="{ width: `${bar_width(bar.count)}%` }" />
            <span>{{ bar.count }}</span>
          </div>
        </div>
        <div class="res-pop__pins">
          <div class="res-pop__row">
            <span class="res-pop__label">Kept fine</span>
            <Button size="small" severity="secondary" data-testid="resolution-keep-region" :disabled="stock === null" @click="open_pin_form">
              <IconFocus2 :size="14" /> Keep a region fine
            </Button>
          </div>
          <form v-if="pin_form_open" class="res-pop__pin-form" @submit.prevent="save_pin">
            <Button type="button" size="small" severity="secondary" data-testid="resolution-pick-corners" @click="emit('pick_corners')">
              Pick XY corners in viewport
            </Button>
            <div class="res-pop__pin-coordinates" aria-hidden="true"><span>Axis</span><span>Minimum</span><span>Maximum</span></div>
            <div v-for="(axis, i) in axes" :key="axis" class="res-pop__pin-coordinates">
              <label :for="`pin-min-${axis}`">{{ axis }} (mm)</label>
              <input :id="`pin-min-${axis}`" v-model.number="pin_min[i]" type="number" step="any" required :aria-label="`${axis} minimum (mm)`">
              <input v-model.number="pin_max[i]" type="number" step="any" required :aria-label="`${axis} maximum (mm)`">
            </div>
            <div class="res-pop__row">
              <label for="pin-level">Level</label>
              <select id="pin-level" v-model.number="pin_level">
                <option v-for="level in levels" :key="level" :value="level">L{{ level }}</option>
              </select>
              <Button type="submit" size="small" :disabled="saving || !valid_pin">Keep fine</Button>
            </div>
          </form>
          <div v-for="pin in pins" :key="pin.pin_id" class="res-pop__pin" data-testid="resolution-pin">
            <span>{{ pin.pin_id }} · L{{ pin.level }}</span>
            <Button
              size="small"
              text
              severity="danger"
              :aria-label="`Remove ${pin.pin_id}`"
              :data-testid="`resolution-unpin-${pin.pin_id}`"
              @click="emit('unpin', pin.pin_id)"
            >
              <IconTrash :size="14" />
            </Button>
          </div>
        </div>
      </div>
    </Popover>
  </div>
</template>

<script setup lang="ts">
// External
import { IconFocus2, IconGridDots, IconLoader2, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import InputNumber from 'primevue/inputnumber';
import Popover from 'primevue/popover';
import SelectButton from 'primevue/selectbutton';
import ToggleSwitch from 'primevue/toggleswitch';
import { computed, ref, watch } from 'vue';

// Ours
import type { FlowStateKind, PinRequest, PinView, ResolutionMode, WorkpieceSummary } from '@shared-types/generated';
import type { QualityPreset } from '../stores/resolution';

/** Inputs. */
interface Props {
    /** Optimized or Full. */
    mode: ResolutionMode;
    /** Quality preset. */
    quality: QualityPreset;
    /** Memory in use, MB. */
    memory_mb: number;
    /** Budget, MB (0 = unlimited). */
    memory_budget_mb: number;
    /** Refinements queued or running. */
    refine_queue: number;
    /** Flow state. */
    flow_state: FlowStateKind;
    /** Level-0 pitch, mm. */
    pitch_mm: number | null;
    /** Cells per level. */
    histogram: { level: number; count: number }[];
    /** User pins. */
    pins: PinView[];
    /** Bounds in the workpiece frame, in millimetres. */
    stock: WorkpieceSummary | null;
    /** Two XY corner picks in millimetres. */
    picked_corners?: [[number, number], [number, number]] | null;
    /** Level overlay shown. */
    show_resolution_map: boolean;
    /** A change is being saved. */
    saving: boolean;
}

const props = defineProps<Props>();
const emit = defineEmits<{
    set_mode: [mode: ResolutionMode];
    set_quality: [quality: QualityPreset];
    set_budget: [mb: number];
    set_show_map: [on: boolean];
    resample: [];
    keep_region: [pin: PinRequest];
    pick_corners: [];
    unpin: [pin_id: string];
}>();

const popover = ref<InstanceType<typeof Popover> | null>(null);
const axes = ['X', 'Y', 'Z'] as const;
const levels = Array.from({ length: 9 }, (_, index) => -index);
const pin_form_open = ref(false);
const pin_min = ref<PinRequest['min']>([0, 0, 0]);
const pin_max = ref<PinRequest['max']>([0, 0, 0]);
const pin_level = ref(0);
const valid_pin = computed(() => pin_min.value.every((value, i) => {
    const max = pin_max.value[i] ?? Number.NaN;
    return Number.isFinite(value) && Number.isFinite(max) && value <= max;
}));

watch(() => props.picked_corners, corners => {
    if (!corners || !pin_form_open.value) return;
    const [a, b] = corners;
    pin_min.value = [Math.min(a[0], b[0]), Math.min(a[1], b[1]), pin_min.value[2]];
    pin_max.value = [Math.max(a[0], b[0]), Math.max(a[1], b[1]), pin_max.value[2]];
});

watch(() => props.stock?.id, () => { pin_form_open.value = false; });

/** Starts from the current stock bounds and lets the operator narrow the pin. */
function open_pin_form(): void {
    if (props.stock === null) return;
    pin_min.value = [...props.stock.bounds_min_mm];
    pin_max.value = [...props.stock.bounds_max_mm];
    pin_form_open.value = !pin_form_open.value;
}

/** Sends the typed pin request to the page. */
function save_pin(): void {
    if (!valid_pin.value || props.stock === null) return;
    emit('keep_region', { min: [...pin_min.value], max: [...pin_max.value], level: pin_level.value });
    pin_form_open.value = false;
}
const mode_options = [{ label: 'Optimized', value: 'optimized' }, { label: 'Full', value: 'full' }];
const quality_options = [{ label: 'Draft', value: 'draft' }, { label: 'Balanced', value: 'balanced' }, { label: 'Sharp', value: 'sharp' }];

const mode_label = computed(() => (props.mode === 'full' ? 'Full' : 'Optimized'));
const memory_text = computed(() => (props.memory_budget_mb > 0
    ? `${props.memory_mb.toFixed(0)} / ${props.memory_budget_mb} MB`
    : `${props.memory_mb.toFixed(0)} MB`));
const histogram_max = computed(() => Math.max(1, ...props.histogram.map(bar => bar.count)));

/** Bar width in percent. */
function bar_width(count: number): number {
    return (100 * count) / histogram_max.value;
}

/** Opens or closes the popover. */
function toggle(event: Event): void {
    popover.value?.toggle(event);
}
</script>

<style scoped>
.res-pill__button { display: inline-flex; align-items: center; gap: 0.35rem; padding: 0.2rem 0.6rem; border-radius: 999px; border: 1px solid #3a4048; background: #22262c; color: inherit; font: inherit; font-size: 0.8rem; cursor: pointer; }
.res-pill__button:focus-visible { outline: 2px solid #6ea8fe; outline-offset: 2px; }
.res-pill__memory { opacity: 0.8; }
.res-pill__queue { display: inline-flex; align-items: center; gap: 0.15rem; }
.res-pill__flow--throttled { color: #f2c94c; }
.res-pill__flow--held { color: #ff9f7a; font-weight: 600; }
.res-pop { display: flex; flex-direction: column; gap: 0.6rem; min-width: 0; max-height: min(30rem, 70dvh); overflow: auto; }
.res-pop__row { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; }
.res-pop__label { min-width: 8rem; font-size: 0.85rem; opacity: 0.85; }
.res-pop__saving { font-size: 0.75rem; opacity: 0.7; }
.res-pop__hist { display: flex; flex-direction: column; gap: 0.15rem; font-size: 0.75rem; }
.res-pop__bar { display: grid; grid-template-columns: 2rem 1fr 4rem; align-items: center; gap: 0.35rem; }
.res-pop__fill { height: 0.5rem; background: #6ea8fe; border-radius: 2px; }
.res-pop__pin { display: flex; justify-content: space-between; align-items: center; font-size: 0.8rem; }
.res-pop__pin-form { display: grid; gap: 0.45rem; margin-block: 0.6rem; font-size: 0.8rem; }
.res-pop__pin-coordinates { display: grid; grid-template-columns: 3.25rem 1fr 1fr; align-items: center; gap: 0.45rem; }
.res-pop__pin-form input, .res-pop__pin-form select { min-width: 0; padding: 0.25rem; color: inherit; background: transparent; border: 1px solid currentColor; border-radius: 0.2rem; }
</style>
