<template>
  <div v-if="editor.definition" class="heads-builder">
    <h3>Heads on the motion platform</h3>
    <ul class="heads-builder__list">
      <li v-for="(head, index) in editor.definition.tools" :key="head.mount_id" :data-head="head.mount_id">
        <strong>{{ head.mount_id }}</strong>
        <span>on {{ head.attached_to }}, carries {{ devices_on(editor.definition, head.mount_id).join(', ') || head.default_tool || 'nothing' }}</span>
        <Button
          severity="danger" text size="small" :aria-label="`Remove head ${head.mount_id}`" :disabled="is_read_only"
          @click="editor.edit(remove_head(editor.definition, index))"
        ><template #icon><IconTrash :size="16" /></template></Button>
        <FindingList :path="`/tools/${index}`" />
      </li>
    </ul>
    <div class="heads-builder__add">
      <Select v-model="link_id" :options="links" aria-label="Part carrying the new head" placeholder="Part carrying it" size="small" :disabled="is_read_only" />
      <Select v-model="device_id" :options="devices" aria-label="Device of the new head" placeholder="Device" size="small" show-clear :disabled="is_read_only" />
      <Button label="Add head" size="small" data-testid="add-head" :disabled="is_read_only || !link_id" @click="add">
        <template #icon><IconPlus :size="16" /></template>
      </Button>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { IconPlus, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Select from 'primevue/select';
import { computed, inject, ref } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { builder_read_only_key } from '../builder_keys';
import FindingList from '../fields/FindingList.vue';
import { add_head, devices_on, head_devices, remove_head } from './heads';

/** Which devices ride on the machine, for combinations such as a spindle on a delta. */
const editor = use_definition_editor_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const link_id = ref<string | null>(null);
const device_id = ref<string | null>(null);
const links = computed(() => (editor.definition?.tree.links ?? []).map(link => link.link_id));
const devices = computed(() => editor.definition ? head_devices(editor.definition).map(item => item.peripheral_id) : []);

/** Adds the chosen head. */
function add(): void {
    if (!editor.definition || !link_id.value) return;
    if (editor.edit(add_head(editor.definition, link_id.value, device_id.value))) device_id.value = null;
}
</script>

<style scoped>
.heads-builder__list { list-style: none; padding: 0; margin: 0 0 0.5rem; }
.heads-builder__list li, .heads-builder__add { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; }
</style>
