<template>
  <FieldRow v-slot="slot" :label="field.label" :path="path">
    <ToggleSwitch v-if="field.input === 'flag'" :input-id="slot.id" :model-value="value === true" :disabled="slot.is_disabled" @update:model-value="set" />
    <component :is="control.component" v-else v-bind="{ ...control.props, id: slot.id, disabled: slot.is_disabled, describedby: slot.describedby }" @commit="set" />
  </FieldRow>
</template>

<script setup lang="ts">
// External
import ToggleSwitch from 'primevue/toggleswitch';
import { computed } from 'vue';
import type { Component } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import EnumSelect from '../fields/EnumSelect.vue';
import FieldRow from '../fields/FieldRow.vue';
import LinkSelect from '../fields/LinkSelect.vue';
import MaterialSelect from '../fields/MaterialSelect.vue';
import PinSelect from '../fields/PinSelect.vue';
import UnitInput from '../fields/UnitInput.vue';
import VectorInput from '../fields/VectorInput.vue';
import type { DeviceField } from './device_fields';
import DeviceText from './DeviceText.vue';

/** One setting of a device, drawn by what kind of value it is. */
const props = defineProps<{ field: DeviceField; base: string; board_id: string | null }>();

const editor = use_definition_editor_store();
const path = computed(() => `${props.base}/${props.field.path}`);
const value = computed(() => editor.value_at(path.value));
const as_text = computed(() => typeof value.value === 'string' ? value.value : null);
/** The control for the field and what it is given. */
const control = computed((): { component: Component; props: Record<string, unknown> } => {
    const { input, unit, options, need, label } = props.field;
    const number = typeof value.value === 'number' ? value.value : null;
    switch (input) {
        case 'number':
        case 'optional_number':
            return { component: UnitInput, props: { model_value: number, unit, is_nullable: input === 'optional_number' } };
        case 'pin':
        case 'optional_pin':
            return { component: PinSelect, props: { model_value: as_text.value, board_id: props.board_id ?? '', need, label } };
        case 'enum': return { component: EnumSelect, props: { model_value: as_text.value, options } };
        case 'link': return { component: LinkSelect, props: { model_value: as_text.value } };
        case 'material': return { component: MaterialSelect, props: { model_value: as_text.value } };
        case 'vector': {
            const vector = Array.isArray(value.value) ? value.value as number[] : [0, 0, 0];
            return { component: VectorInput, props: { model_value: vector, unit, label } };
        }
        case 'mount': {
            const found = Object.fromEntries((editor.definition?.tools ?? []).map(item => [item.mount_id, { label: `${item.mount_id} (takes ${item.accepts.join(', ')})` }]));
            return { component: EnumSelect, props: { model_value: as_text.value, options: found } };
        }
        case 'device': {
            const wanted = (editor.definition?.peripherals ?? []).filter(item => item.type === props.field.of);
            const found = Object.fromEntries(wanted.map(item => [item.peripheral_id, { label: item.name || item.peripheral_id }]));
            return { component: EnumSelect, props: { model_value: as_text.value, options: found } };
        }
        default: return { component: DeviceText, props: { model_value: as_text.value } };
    }
});

/** Commits a value; clearing an optional pin or number stores null, a required one an empty value. */
function set(next: unknown): void {
    const empty = props.field.input.startsWith('optional') || props.field.input === 'link' ? null : '';
    editor.edit([{ op: 'set', path: path.value, value: next === null || next === '' ? empty : next }]);
}
</script>
