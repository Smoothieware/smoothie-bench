<template>
  <div class="axis-actions">
    <div class="axis-actions__row">
      <Select v-model="new_axis" :options="free" aria-label="Letter of the new axis" placeholder="Axis letter" size="small" :disabled="is_read_only || free.length === 0" data-testid="new-axis" />
      <Button size="small" data-testid="add-axis" :disabled="is_read_only || !new_axis" @click="add"><IconPlus :size="16" /> Add axis</Button>
    </div>
    <div class="axis-actions__row">
      <Button size="small" outlined data-testid="add-extruder-motor" :disabled="is_read_only || !has_free_motor" @click="add_extruder"><IconPlus :size="16" /> Add extruder motor</Button>
      <label class="axis-actions__check"><Checkbox v-model="with_device" binary :disabled="is_read_only" /> also create the extruder device</label>
      <small v-if="!has_free_motor">All six motors of the board are in use.</small>
    </div>
    <div v-if="definition.axes.length > 1" class="axis-actions__row">
      <span>Copy speed, acceleration and steps per unit of</span>
      <Select v-model="source" :options="axis_ids" aria-label="Axis to copy from" placeholder="axis" size="small" :disabled="is_read_only" />
      <span>to</span>
      <MultiSelect v-model="targets" :options="target_ids" aria-label="Axes to copy to" placeholder="axes" size="small" :disabled="is_read_only || !source" />
      <Button size="small" outlined data-testid="copy-axis" :disabled="is_read_only || !source || targets.length === 0" @click="copy">Copy</Button>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { IconPlus } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Checkbox from 'primevue/checkbox';
import MultiSelect from 'primevue/multiselect';
import Select from 'primevue/select';
import { computed, inject, ref } from 'vue';
import type { MachineDefinition } from '@shared-types/generated';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { builder_read_only_key } from '../builder_keys';
import { add_axis, add_extruder_motor, copy_axis_settings, free_actuator, free_axis_ids } from './axis_patches';

/** Adding axes and extruder motors, and copying settings between axes. */
const props = defineProps<{ definition: MachineDefinition; board_id: string | null }>();

const editor = use_definition_editor_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const new_axis = ref<string | null>(null);
const with_device = ref(true);
const source = ref<string | null>(null);
const targets = ref<string[]>([]);
const free = computed(() => free_axis_ids(props.definition));
const has_free_motor = computed(() => free_actuator(props.definition, props.board_id) !== null);
const axis_ids = computed(() => props.definition.axes.map(item => item.axis_id));
/** Copying only makes sense between axes of the same kind. */
const target_ids = computed(() => {
    const kind = props.definition.axes.find(item => item.axis_id === source.value)?.kind;
    return props.definition.axes.filter(item => item.axis_id !== source.value && item.kind === kind).map(item => item.axis_id);
});

/** Adds the chosen axis. */
function add(): void {
    if (new_axis.value && editor.edit(add_axis(props.definition, new_axis.value, props.board_id))) new_axis.value = null;
}

/** Adds an extruder motor. */
function add_extruder(): void {
    editor.edit(add_extruder_motor(props.definition, { board: props.board_id, with_device: with_device.value }));
}

/** Copies the settings as one undo step. */
function copy(): void {
    if (!source.value) return;
    const wanted = targets.value.filter(id => target_ids.value.includes(id));
    editor.edit(copy_axis_settings(props.definition, source.value, wanted));
    targets.value = [];
}
</script>

<style scoped>
.axis-actions { display: grid; gap: 0.6rem; margin-top: 1rem; }
.axis-actions__row { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; }
.axis-actions__check { display: inline-flex; align-items: center; gap: 0.35rem; }
</style>
