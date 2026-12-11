<template>
  <form class="stock" @submit.prevent="submit">
    <div class="stock__row">
      <label for="stock-kind">Shape</label>
      <SelectButton
        v-model="form.kind"
        input-id="stock-kind"
        :options="KIND_OPTIONS"
        option-label="label"
        option-value="value"
        :allow-empty="false"
        data-testid="stock-kind"
      />
    </div>
    <div v-if="is_file_kind(form.kind)" class="stock__row">
      <label for="stock-file">{{ form.kind === 'import_mesh' ? 'Closed mesh (STL or OBJ, millimetres)' : 'Saved workpiece (.sbwp)' }}</label>
      <input
        id="stock-file" :key="form.kind" type="file" :accept="form.kind === 'import_mesh' ? '.stl,.obj' : '.sbwp'"
        data-testid="stock-file" @change="choose_file"
      >
      <small v-if="validation.errors.file" class="stock__error" data-testid="error-file">{{ validation.errors.file }}</small>
      <small v-if="form.kind === 'from_sbwp'" class="stock__muted">The file decides the material and the pitch.</small>
    </div>
    <template v-else-if="form.kind === 'extrusion'">
      <div class="stock__row">
        <label for="stock-outline">Outline in X Y (mm), one point per line</label>
        <Textarea id="stock-outline" v-model="form.outline" rows="6" size="small" fluid data-testid="stock-outline" />
        <small v-if="validation.errors.outline" class="stock__error" data-testid="error-outline">{{ validation.errors.outline }}</small>
      </div>
      <div class="stock__row">
        <label for="stock-height">Height along Z (mm)</label>
        <InputNumber v-model="form.length_mm" input-id="stock-height" :min="0" :max-fraction-digits="3" size="small" fluid data-testid="stock-height" />
        <small v-if="validation.errors.length" class="stock__error">{{ validation.errors.length }}</small>
      </div>
    </template>
    <div v-else-if="form.kind !== 'cylinder' && form.kind !== 'tube'" class="stock__row">
      <label>Size X Y Z (mm)</label>
      <div class="stock__triple">
        <InputNumber
          v-for="(axis, index) in AXES"
          :key="axis"
          v-model="form.size_mm[index]"
          :aria-label="`size ${axis}`"
          :min="0"
          :max-fraction-digits="3"
          size="small"
          fluid
          :data-testid="`stock-size-${axis}`"
        />
      </div>
      <small v-if="validation.errors.size" class="stock__error" data-testid="error-size">{{ validation.errors.size }}</small>
    </div>
    <template v-else>
      <div class="stock__row">
        <label>{{ form.kind === 'tube' ? 'Outer diameter, length (mm)' : 'Diameter, length (mm)' }}</label>
        <div class="stock__triple">
          <InputNumber v-model="form.diameter_mm" aria-label="diameter" :min="0" :max-fraction-digits="3" size="small" fluid data-testid="stock-diameter" />
          <InputNumber v-model="form.length_mm" aria-label="length" :min="0" :max-fraction-digits="3" size="small" fluid data-testid="stock-length" />
          <Select v-model="form.axis" :options="CYLINDER_AXES" aria-label="axis" size="small" data-testid="stock-axis" />
        </div>
        <small v-if="validation.errors.diameter" class="stock__error">{{ validation.errors.diameter }}</small>
        <small v-if="validation.errors.length" class="stock__error">{{ validation.errors.length }}</small>
      </div>
      <div v-if="form.kind === 'tube'" class="stock__row">
        <label for="stock-inner">Inner diameter (mm)</label>
        <InputNumber v-model="form.inner_diameter_mm" input-id="stock-inner" :min="0" :max-fraction-digits="3" size="small" fluid data-testid="stock-inner" />
        <small v-if="validation.errors.inner" class="stock__error" data-testid="error-inner">{{ validation.errors.inner }}</small>
      </div>
  </template>
  <div class="stock__row">
    <label>Origin X Y Z in the part frame (mm)</label>
    <div class="stock__triple">
      <InputNumber
        v-for="(axis, index) in AXES"
        :key="axis"
        v-model="form.origin_mm[index]"
        :aria-label="`origin ${axis}`"
        :max-fraction-digits="3"
        size="small"
        fluid
        :data-testid="`stock-origin-${axis}`"
      />
    </div>
    <small v-if="validation.errors.origin" class="stock__error">{{ validation.errors.origin }}</small>
  </div>
  <div v-if="can_turn(form.kind)" class="stock__row">
    <label>Turn about X Y Z (degrees)</label>
    <div class="stock__triple">
      <InputNumber
        v-for="(axis, index) in AXES"
        :key="axis"
        v-model="form.rotation_deg[index]"
        :aria-label="`turn about ${axis}`"
        :max-fraction-digits="3"
        size="small"
        fluid
        :data-testid="`stock-turn-${axis}`"
      />
    </div>
    <small v-if="validation.errors.rotation" class="stock__error">{{ validation.errors.rotation }}</small>
  </div>
  <div v-if="form.kind !== 'from_sbwp'" class="stock__row">
    <label for="stock-material">Material</label>
    <Select
      v-model="form.material"
      input-id="stock-material"
      :options="[...MATERIAL_OPTIONS]"
      editable
      size="small"
      data-testid="stock-material"
    />
    <small v-if="validation.errors.material" class="stock__error">{{ validation.errors.material }}</small>
  </div>
  <div v-if="form.kind !== 'from_sbwp'" class="stock__row">
    <label for="stock-pitch">Pitch (mm, {{ MIN_PITCH_MM }} to {{ MAX_PITCH_MM }})</label>
    <InputNumber
      v-model="form.pitch_mm"
      input-id="stock-pitch"
      :min="MIN_PITCH_MM"
      :max="MAX_PITCH_MM"
      :min-fraction-digits="2"
      :max-fraction-digits="3"
      :step="0.01"
      show-buttons
      size="small"
      fluid
      data-testid="stock-pitch"
    />
    <Slider
      :model-value="pitch_to_slider(form.pitch_mm ?? DEFAULT_PITCH_MM)" :min="0" :max="100" aria-label="Pitch, logarithmic scale"
      data-testid="stock-pitch-slider" @update:model-value="(position: number | number[]) => form.pitch_mm = slider_to_pitch(Number(position))"
    />
    <div class="stock__presets" role="group" aria-label="Pitch presets">
      <Button
        v-for="preset in PITCH_PRESETS"
        :key="preset.label"
        type="button"
        size="small"
        :severity="form.pitch_mm === preset.pitch_mm ? 'primary' : 'secondary'"
        :data-testid="`stock-pitch-${preset.label.toLowerCase()}`"
        @click="form.pitch_mm = preset.pitch_mm"
      >
        {{ preset.label }} {{ preset.pitch_mm }}
      </Button>
    </div>
    <small v-if="validation.errors.pitch" class="stock__error" data-testid="error-pitch">{{ validation.errors.pitch }}</small>
  </div>
  <div class="stock__row">
    <label for="stock-mode">Resolution mode</label>
    <Select
      v-model="form.resolution_mode"
      input-id="stock-mode"
      :options="[...MODE_OPTIONS]"
      option-label="label"
      option-value="value"
      size="small"
      data-testid="stock-mode"
    />
  </div>
  <div class="stock__row">
    <label for="stock-id">Id and name</label>
    <div class="stock__pair">
      <InputText id="stock-id" v-model="form.id" size="small" data-testid="stock-id" />
      <InputText v-model="form.name" aria-label="name" size="small" data-testid="stock-name" />
    </div>
    <small v-if="validation.errors.id" class="stock__error" data-testid="error-id">{{ validation.errors.id }}</small>
  </div>
  <div class="stock__estimate" data-testid="stock-estimate" :aria-busy="is_estimating">
    <IconDatabase :size="16" />
    <span v-if="estimate !== null">
      {{ format_bytes(estimate.full_resolution_bytes) }} at full resolution
      (optimized about {{ format_bytes(estimate.optimized_estimate_bytes) }}),
      {{ estimate.cells.toLocaleString('en') }} cells
    </span>
    <span v-else-if="is_estimating">Estimating memory…</span>
    <span v-else class="stock__muted">Memory estimate appears when the form is valid.</span>
  </div>
  <ul v-if="estimate !== null && (estimate.warnings.length > 0 || !estimate.fits_budget_full)" class="stock__warnings" data-testid="stock-warnings">
    <li v-for="warning in estimate.warnings" :key="warning"><IconAlertTriangle :size="14" /> {{ warning }}</li>
    <li v-if="!estimate.fits_budget_full">
      <IconAlertTriangle :size="14" /> Full resolution exceeds the memory budget; try a pitch of {{ estimate.suggested_pitch_mm }} mm.
      <Button type="button" size="small" severity="secondary" data-testid="stock-use-suggested" @click="form.pitch_mm = estimate.suggested_pitch_mm">
        Use pitch {{ estimate.suggested_pitch_mm }}
      </Button>
    </li>
  </ul>
  <p v-if="problem !== null" class="stock__error" role="alert" data-testid="stock-problem">{{ problem.message }}</p>
  <div class="stock__actions">
    <Button v-if="!hide_cancel" type="button" severity="secondary" text data-testid="stock-cancel" @click="emit('cancel')">Cancel</Button>
    <Button type="submit" :disabled="!validation.is_valid || is_busy || full_too_big" data-testid="stock-submit">
      <IconPlus :size="16" /> {{ submit_label ?? 'Create stock' }}
    </Button>
  </div>
</form>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconDatabase, IconPlus } from '@tabler/icons-vue';
import Button from 'primevue/button';
import InputNumber from 'primevue/inputnumber';
import InputText from 'primevue/inputtext';
import Select from 'primevue/select';
import SelectButton from 'primevue/selectbutton';
import Slider from 'primevue/slider';
import Textarea from 'primevue/textarea';
import { computed, markRaw, onBeforeUnmount, ref, watch } from 'vue';

// Ours
import type { WorkpieceCreate } from '@shared-types/generated';
import {
    DEFAULT_PITCH_MM, ESTIMATE_DEBOUNCE_MS, MATERIAL_OPTIONS, MAX_PITCH_MM, MIN_PITCH_MM, MODE_OPTIONS, PITCH_PRESETS, can_turn, default_form, format_bytes,
    form_from_create, is_file_kind, pitch_to_slider, slider_to_pitch, validate_form,
} from '../format/stock_form';
import type { WorkpieceEstimate } from '../services/WorkpieceService';
import type { WorkpieceProblem } from '../stores/workpiece';

/** Inputs. */
interface Props {
    /** Latest estimate from the server. */
    estimate: WorkpieceEstimate | null;
    /** An estimate request is running. */
    is_estimating: boolean;
    /** A create command is running. */
    is_busy: boolean;
    /** Last server problem. */
    problem: WorkpieceProblem | null;
    /** The request to start the form from (the defaults without one). */
    initial?: WorkpieceCreate | null;
    /** No Cancel button (the form is a page, not a dialog). */
    hide_cancel?: boolean;
    /** Text of the submit button when it does not create stock at once. */
    submit_label?: string;
}

const props = defineProps<Props>();

const emit = defineEmits<{
    /** The user gave up. */
    cancel: [];
    /** The validated request to create, with the file of mesh stock. */
    submit: [create: WorkpieceCreate, file: File | null];
    /** A valid draft settled (debounced); the parent asks for an estimate. */
    draft: [create: WorkpieceCreate, mesh: File | null];
}>();

const KIND_OPTIONS = [
    { label: 'Box', value: 'box' },
    { label: 'Cylinder', value: 'cylinder' },
  { label: 'Tube', value: 'tube' },
  { label: 'Extrusion', value: 'extrusion' },
    { label: 'Mesh file', value: 'import_mesh' },
  { label: 'Saved workpiece', value: 'from_sbwp' },
  { label: 'Empty', value: 'empty' },
];
const AXES = ['X', 'Y', 'Z'] as const;
const CYLINDER_AXES = ['x', 'y', 'z'];

const form = ref(props.initial ? form_from_create(props.initial) : default_form());
const validation = computed(() => validate_form(form.value));
/** Full mode was chosen and the server says it would not fit (it refuses such a create, RES_FULL_TOO_BIG). */
const full_too_big = computed(() => form.value.resolution_mode === 'full' && props.estimate !== null && !props.estimate.fits_budget_full);
let debounce_timer: ReturnType<typeof setTimeout> | null = null;

/** The file to send with the request: only file stock has one. */
function chosen_file(): File | null {
    return is_file_kind(form.value.kind) ? form.value.stock_file : null;
}

/** Takes the file picked in the input. */
function choose_file(event: Event): void {
    const file = event.target instanceof HTMLInputElement ? event.target.files?.[0] : undefined;
    // Kept raw: the request needs the browser's own object, not a reactive proxy of it.
    form.value.stock_file = file === undefined ? null : markRaw(file);
}

/** Emits the request when the form is valid. */
function submit(): void {
    if (validation.value.create !== null) {
        emit('submit', validation.value.create, chosen_file());
    }
}

/** Cancels a pending estimate request. */
function clear_timer(): void {
    if (debounce_timer !== null) {
        clearTimeout(debounce_timer);
        debounce_timer = null;
    }
}

// Side effect only: a file picked for one kind of stock is not sent as another.
watch(() => form.value.kind, () => {
    form.value.stock_file = null;
});

// Side effect only: ask the parent for an estimate once the form settles.
watch(() => validation.value.create, create => {
    clear_timer();
    if (create !== null) {
        debounce_timer = setTimeout(() => {
            debounce_timer = null;
            emit('draft', create, chosen_file());
        }, ESTIMATE_DEBOUNCE_MS);
    }
}, { immediate: true });

onBeforeUnmount(clear_timer);
</script>

<style scoped>
.stock { display: grid; grid-template-columns: minmax(0, 1fr); gap: 0.85rem; }
.stock :deep(.p-selectbutton) { flex-wrap: wrap; }
.stock__row { display: grid; gap: 0.3rem; }
.stock__row label { font-size: 0.8rem; color: #9aa3ad; }
.stock__triple { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 0.4rem; }
.stock__presets { display: flex; flex-wrap: wrap; gap: 0.3rem; }
.stock__pair { display: grid; grid-template-columns: 1fr 1fr; gap: 0.4rem; }
.stock__estimate { display: flex; align-items: center; gap: 0.4rem; font-size: 0.85rem; padding: 0.5rem; background: #1d2126; border-radius: 6px; }
.stock__muted { color: #9aa3ad; }
.stock__warnings { margin: 0; padding: 0; list-style: none; display: grid; gap: 0.25rem; font-size: 0.8rem; color: #f5c36b; }
.stock__warnings li { display: flex; align-items: center; gap: 0.35rem; }
.stock__error { color: #ffb4a8; font-size: 0.8rem; margin: 0; }
.stock__actions { display: flex; justify-content: flex-end; gap: 0.5rem; }
</style>
