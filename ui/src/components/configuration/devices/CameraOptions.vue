<template>
  <div class="camera-options">
    <p v-if="render_url" data-testid="camera-url">Image address (saved camera): <CopyableUrl :url="render_url" /></p>
    <FieldRow v-slot="slot" label="Camera mount" :path="`${base}/mount/kind`">
      <EnumSelect :id="slot.id" :model_value="camera.mount.kind" :options="mounts" :disabled="slot.is_disabled" @commit="choose(mounts, 'mount', $event)" />
    </FieldRow>
    <DeviceField v-for="field in mounts[camera.mount.kind]?.fields ?? []" :key="field.path" :field="field" :base="base" :board_id="null" />
    <FieldRow v-slot="slot" label="Projection" :path="`${base}/lens/kind`">
      <EnumSelect :id="slot.id" :model_value="lens_choice" :options="lenses" :disabled="slot.is_disabled" @commit="choose(lenses, 'lens', $event)" />
    </FieldRow>
    <DeviceField v-for="field in lens_fields" :key="field.path" :field="field" :base="base" :board_id="null" />
    <Button v-if="camera.lens.kind === 'pinhole'" size="small" text :disabled="is_read_only" @click="toggle_distortion">
      {{ camera.lens.distortion ? 'Remove lens distortion' : 'Add lens distortion' }}
    </Button>
    <FieldRow v-slot="slot" label="Background" :path="`${base}/image/background/kind`">
      <EnumSelect :id="slot.id" :model_value="camera.image.background.kind" :options="CAMERA_BACKGROUNDS" :disabled="slot.is_disabled" @commit="choose(CAMERA_BACKGROUNDS, 'image/background', $event)" />
    </FieldRow>
    <DeviceField v-for="field in CAMERA_BACKGROUNDS[camera.image.background.kind]?.fields ?? []" :key="field.path" :field="field" :base="base" :board_id="null" />
    <FieldRow v-slot="slot" label="Lighting" :path="`${base}/lighting/kind`">
      <EnumSelect :id="slot.id" :model_value="camera.lighting.kind" :options="CAMERA_LIGHTING" :disabled="slot.is_disabled" @commit="choose(CAMERA_LIGHTING, 'lighting', $event)" />
    </FieldRow>
    <DeviceField v-for="field in CAMERA_LIGHTING[camera.lighting.kind]?.fields ?? []" :key="field.path" :field="field" :base="base" :board_id="null" />
    <template v-if="camera.lighting.kind === 'camera'">
      <fieldset v-for="(light, index) in camera.lighting.lights" :key="index">
        <legend>{{ CAMERA_LIGHTS[light.kind]?.label }}</legend>
        <DeviceField v-for="field in CAMERA_LIGHTS[light.kind]?.fields ?? []" :key="field.path" :field="field" :base="`${base}/lighting/lights/${index}`" :board_id="null" />
        <Button size="small" text :disabled="is_read_only" @click="remove_entry('lighting/lights', index)">Remove light</Button>
      </fieldset>
      <FieldRow v-if="camera.lighting.lights.length < 16" v-slot="slot" label="Add camera light" :path="`${base}/lighting/lights`">
        <EnumSelect :id="slot.id" :key="camera.lighting.lights.length" :model_value="null" placeholder="Choose a light" :options="CAMERA_LIGHTS" :disabled="slot.is_disabled" @commit="add_entry(CAMERA_LIGHTS, 'lighting/lights', $event)" />
      </FieldRow>
    </template>
    <details class="camera-options__effects">
      <summary>Sensor effects</summary>
      <fieldset v-for="(effect, index) in camera.effects" :key="index">
        <legend>{{ CAMERA_EFFECTS[effect.kind]?.label }}</legend>
        <DeviceField v-for="field in CAMERA_EFFECTS[effect.kind]?.fields ?? []" :key="field.path" :field="field" :base="`${base}/effects/${index}`" :board_id="null" />
        <Button size="small" text :disabled="is_read_only" @click="remove_entry('effects', index)">Remove effect</Button>
      </fieldset>
      <FieldRow v-if="camera.effects.length < 8" v-slot="slot" label="Add sensor effect" :path="`${base}/effects`">
        <EnumSelect :id="slot.id" :key="camera.effects.length" :model_value="null" placeholder="Choose an effect" :options="CAMERA_EFFECTS" :disabled="slot.is_disabled" @commit="add_entry(CAMERA_EFFECTS, 'effects', $event)" />
      </FieldRow>
    </details>
  </div>
</template>

<script setup lang="ts">
// External
import type { CameraDefinition } from '@shared-types/generated';
import Button from 'primevue/button';
import { computed, inject, ref } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import CopyableUrl from '../../common/CopyableUrl.vue';
import { builder_read_only_key } from '../builder_keys';
import EnumSelect from '../fields/EnumSelect.vue';
import FieldRow from '../fields/FieldRow.vue';
import {
    CAMERA_BACKGROUNDS, CAMERA_DEPTH_FIELDS, CAMERA_DISTORTION_FIELDS, CAMERA_EFFECTS,
    CAMERA_LIGHTING, CAMERA_LIGHTS, camera_lenses, camera_mounts,
} from './camera_fields';
import type { CameraChoices } from './camera_fields';
import DeviceField from './DeviceField.vue';

const props = defineProps<{ camera: CameraDefinition; base: string }>();
const editor = use_definition_editor_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const mounts = computed(() => camera_mounts(editor.definition?.tree.root ?? ''));
const render_url = computed(() => {
    const machine = editor.definition?.machine_id;
    return machine ? `${window.location.origin}/api/v1/machines/${machine}/cameras/${props.camera.id}/render.png` : null;
});
const lenses = computed(() => camera_lenses(props.camera.image));
const lens_choice = computed(() => {
    const lens = props.camera.lens;
    if (lens.kind === 'orthographic') return lens.kind;
    return lens.intrinsics ? 'calibrated' : 'fov';
});
const lens_fields = computed(() => {
    const lens = props.camera.lens;
    return [
        ...(lenses.value[lens_choice.value]?.fields ?? []), ...CAMERA_DEPTH_FIELDS,
        ...(lens.kind === 'pinhole' && lens.distortion ? CAMERA_DISTORTION_FIELDS : []),
    ];
});

/** A type change replaces the entire union value in one undoable edit. */
function choose<T>(choices: CameraChoices<T>, member: string, key: string | null): void {
    const choice = choices[key ?? ''];
    if (choice) editor.edit([{ op: 'set', path: `${props.base}/${member}`, value: choice.create() }]);
}

function toggle_distortion(): void {
    if (props.camera.lens.kind !== 'pinhole') return;
    const path = `${props.base}/lens/distortion`;
    if (props.camera.lens.distortion) {
        editor.edit([{ op: 'remove', path }]);
    } else {
        editor.edit([{ op: 'set', path, value: { k1: 0, k2: 0, k3: 0, p1: 0, p2: 0 } }]);
    }
}

function add_entry<T>(choices: CameraChoices<T>, member: string, key: string | null): void {
    const choice = choices[key ?? ''];
    if (choice) editor.edit([{ op: 'add', path: `${props.base}/${member}/-`, value: choice.create() }]);
}

function remove_entry(member: string, index: number): void {
    editor.edit([{ op: 'remove', path: `${props.base}/${member}/${index}` }]);
}
</script>

<style scoped>
.camera-options__effects { margin-block: 0.6rem; }
.camera-options__effects summary { cursor: pointer; }
.camera-options fieldset { border: 1px solid var(--p-content-border-color); border-radius: 6px; margin-block: 0.6rem; }
</style>
