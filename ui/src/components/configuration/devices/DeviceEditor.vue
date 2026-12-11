<template>
  <div class="device-editor">
    <FieldRow v-for="variant in variants" :key="variant.member" v-slot="slot" :label="variant.label" :path="`${entry.path}/${variant.member}`">
      <EnumSelect
        :id="slot.id" :model_value="choice_of(entry.value[variant.member])" :options="variant.choices" :disabled="slot.is_disabled"
        @commit="(choice: string | null) => choose(variant, choice)"
      />
    </FieldRow>
    <DeviceField v-for="field in fields" :key="field.path" :field="field" :base="entry.path" :board_id="board_id" />
    <SpindleCurve v-if="spindle_curve" :settings="spindle_curve" />
    <ConfigChip
      v-if="laser_pwm && board_id" :board_id="board_id" :section="laser_pwm.section" setting="frequency" :expected="laser_pwm.expected"
    />
    <ExtruderExtras v-if="kind === 'extruder'" :entry="entry" />
    <ToolSlots v-if="kind === 'tool_changer'" :entry="entry" />
    <ServoCurve v-if="kind === 'servo'" :entry="entry" />
    <ProbeInput v-if="kind === 'probe'" :entry="entry" :board_id="board_id" />
    <FieldRow v-if="mount_path" v-slot="slot" label="Tip offset on its mount" :path="mount_path">
      <VectorInput :model_value="offset" label="Tip offset" unit="mm" :disabled="slot.is_disabled" @commit="(value: number[]) => editor.edit([{ op: 'set', path: mount_path!, value }])" />
    </FieldRow>
    <p v-if="kind === 'heater'">Thermal settings reach the simulated board when its simulation file is regenerated, and take effect after the board restarts.</p>
  </div>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import ConfigChip from '../fields/ConfigChip.vue';
import EnumSelect from '../fields/EnumSelect.vue';
import FieldRow from '../fields/FieldRow.vue';
import VectorInput from '../fields/VectorInput.vue';
import { choice_of, DEVICE_FIELDS, DEVICE_VARIANTS } from './device_fields';
import type { DeviceVariant } from './device_fields';
import { mount_offset_path } from './device_patches';
import type { DeviceEntry, DeviceKind } from './device_patches';
import DeviceField from './DeviceField.vue';
import ExtruderExtras from './ExtruderExtras.vue';
import ProbeInput from './ProbeInput.vue';
import ServoCurve from './ServoCurve.vue';
import { laser_pwm_setting, spindle_curve_settings } from './device_facts';
import SpindleCurve from './SpindleCurve.vue';
import ToolSlots from './ToolSlots.vue';

/** All settings of one device, from the tables of its kind and chosen variants. */
const props = defineProps<{ kind: DeviceKind; entry: DeviceEntry; board_id: string | null }>();

const editor = use_definition_editor_store();
const variants = computed(() => DEVICE_VARIANTS[props.kind] ?? []);
const fields = computed(() => [
    ...variants.value.flatMap(variant => variant.choices[choice_of(props.entry.value[variant.member])]?.fields ?? []),
    ...DEVICE_FIELDS[props.kind],
]);
const mount_path = computed(() => {
    const mount = props.entry.value.tool_mount;
    return editor.definition && typeof mount === 'string' ? mount_offset_path(editor.definition, mount) : null;
});
const spindle_curve = computed(() => props.kind === 'spindle' ? spindle_curve_settings(props.entry.value) : null);
const laser_pwm = computed(() => props.kind === 'laser' ? laser_pwm_setting(props.entry.value) : null);
const offset = computed(() => {
    const found = mount_path.value ? editor.value_at(mount_path.value) : null;
    return Array.isArray(found) ? found as number[] : [0, 0, 0];
});

/** Switches a variant, starting from that choice's defaults. */
function choose(variant: DeviceVariant, choice: string | null): void {
    const found = variant.choices[choice ?? ''];
    if (!found || choice === choice_of(props.entry.value[variant.member])) return;
    editor.edit([{ op: 'set', path: `${props.entry.path}/${variant.member}`, value: found.create() }]);
}
</script>
