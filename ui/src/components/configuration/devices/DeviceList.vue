<template>
  <div class="device-list" :data-testid="`devices-${kind}`">
    <h3>{{ title }}</h3>
    <p v-if="entries.length === 0">None on this machine.</p>
    <article v-for="entry in entries" :key="entry.id" class="device-card" :data-device="entry.id">
      <header>
        <strong>{{ entry.value.name || entry.id }}</strong>
        <small>{{ device_summary(entry).join(', ') }}</small>
        <span class="device-card__actions">
          <Button size="small" text :aria-expanded="open === entry.id" :data-testid="`edit-${entry.id}`" @click="open = open === entry.id ? null : entry.id">{{ open === entry.id ? 'Close' : 'Edit' }}</Button>
          <Button size="small" text :disabled="is_read_only" :aria-label="`Duplicate ${entry.id}`" @click="duplicate(entry.id)"><IconCopy :size="16" /></Button>
          <Button size="small" text severity="danger" :disabled="is_read_only" :aria-label="`Delete ${entry.id}`" @click="remove(entry.id)"><IconTrash :size="16" /></Button>
        </span>
      </header>
      <FindingList :path="entry.path" />
      <DeviceEditor v-if="open === entry.id" :kind="kind" :entry="entry" :board_id="board_id" />
      <CameraOptions v-if="open === entry.id && selected_camera !== null" :camera="selected_camera" :base="entry.path" />
      <CameraPreview
        v-if="open === entry.id && selected_camera !== null && editor.definition"
        :machine_id="editor.definition.machine_id"
        :camera="selected_camera"
        :is_saved="!editor.dirty_members.includes('cameras')"
      />
    </article>
    <Button size="small" :disabled="is_read_only || refusal !== null" :data-testid="`add-${kind}`" @click="add"><IconPlus :size="16" /> Add {{ kind.replace('_', ' ') }}</Button>
    <p v-if="refusal !== null" role="status" :data-testid="`refused-${kind}`">{{ refusal }}</p>
  </div>
</template>

<script setup lang="ts">
// External
import { IconCopy, IconPlus, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, inject, ref, watch } from 'vue';
import { useRoute } from 'vue-router';

// Ours
import { use_builder_library_store } from '../../../stores/builder_library';
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { builder_read_only_key } from '../builder_keys';
import FindingList from '../fields/FindingList.vue';
import { add_device, device_summary, devices_of, duplicate_device, remove_device } from './device_patches';
import type { DeviceKind } from './device_patches';
import DeviceEditor from './DeviceEditor.vue';
import CameraOptions from './CameraOptions.vue';
import CameraPreview from './CameraPreview.vue';

/** The devices of one kind: a card each, opening into its editor. */
const props = defineProps<{ kind: DeviceKind; title: string; board_id: string | null }>();

const editor = use_definition_editor_store();
const library = use_builder_library_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const open = ref<string | null>(null);
const entries = computed(() => editor.definition ? devices_of(editor.definition, props.kind) : []);
const selected_camera = computed(() => props.kind === 'camera'
    ? editor.definition?.cameras.find(camera => camera.id === open.value) ?? null
    : null);
void library.load_schema();

const route = useRoute();
// Side effect only: open the device a link names, once the machine is there.
watch(() => [route?.query.device, entries.value.map(item => item.id).join()], () => {
    const wanted = route?.query.device;
    if (typeof wanted === 'string' && entries.value.some(item => item.id === wanted)) open.value = wanted;
}, { immediate: true });

/** Why this machine takes no further device of the kind, or null. */
const refusal = computed(() => {
    const definition = editor.definition;
    if (props.kind !== 'extruder' || !definition) return null;
    const patches = add_device(definition, { kind: 'extruder', defaults: [], board: props.board_id });
    return patches.length > 0 ? null : 'Every motor of the board is in use, so no further extruder fits.';
});

/** Adds a device and opens it. */
function add(): void {
    if (!editor.definition) return;
    const defaults = library.schema?.heater_defaults ?? [];
    if (!editor.edit(add_device(editor.definition, { kind: props.kind, defaults, board: props.board_id }))) return;
    open.value = entries.value.at(-1)?.id ?? null;
}

/** Copies a device. */
function duplicate(id: string): void {
    if (editor.definition) editor.edit(duplicate_device(editor.definition, { kind: props.kind, id, board: props.board_id }));
}

/** Deletes a device; undo brings it back. */
function remove(id: string): void {
    if (editor.definition) editor.edit(remove_device(editor.definition, { kind: props.kind, id }));
}
</script>

<style scoped>
.device-card { border: 1px solid var(--p-content-border-color); border-radius: 6px; padding: 0.5rem 0.75rem; margin-bottom: 0.6rem; }
.device-card header { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; }
.device-card small { color: var(--p-text-muted-color); }
.device-card__actions { margin-left: auto; }
</style>
