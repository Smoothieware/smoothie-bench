<template>
  <section class="library" aria-labelledby="library-title">
    <header class="library__head">
      <h2 id="library-title">Machines</h2>
      <Button data-testid="new-machine" :disabled="library.is_read_only" @click="is_choosing = true">
        <IconPlus :size="16" /> New machine
      </Button>
    </header>
    <p v-if="library.load_state === 'offline'" class="library__banner" role="alert">
      <IconPlugConnectedX :size="18" /> The server cannot be reached. This is the last list it sent, read-only.
      <Button size="small" text @click="void library.refresh()"><IconRefresh :size="14" /> Retry</Button>
    </p>
    <p v-else-if="library.error_message" class="library__banner" role="alert">
      <IconAlertTriangle :size="18" /> {{ library.error_message }}
      <Button size="small" text @click="void library.refresh()"><IconRefresh :size="14" /> Retry</Button>
    </p>
    <p v-if="library.load_state === 'loading' && library.summaries.length === 0" role="status">Loading machines</p>
    <div v-else-if="library.summaries.length === 0 && library.load_state !== 'failed'" class="library__empty">
      <p>No machine yet.</p>
      <Button :disabled="library.is_read_only" @click="library.is_picking = true">Create from template</Button>
    </div>
    <DataTable v-else-if="library.summaries.length > 0" :value="rows" data-key="id">
      <Column header="Name">
        <template #body="{ data }">
          <span :data-testid="`machine-${data.id}`">{{ data.name }}</span>
          <Tag v-if="data.id === library.active_summary?.id" value="active" class="library__tag" />
          <small v-if="data.error" class="library__error"><IconAlertTriangle :size="14" /> {{ data.error }}</small>
        </template>
      </Column>
      <Column header="Processes">
        <template #body="{ data }">{{ data.family_tags.map(words).join(', ') }}</template>
      </Column>
      <Column header="Kinematics">
        <template #body="{ data }">{{ words(data.kinematics) }}</template>
      </Column>
      <Column field="axis_count" header="Axes" />
      <Column header="Last saved">
        <template #body="{ data }">{{ local_time(data.updated_at) }}</template>
      </Column>
      <Column header="Actions">
        <template #body="{ data }">
          <span class="library__actions">
            <Button size="small" text :aria-label="`Work on ${data.name}`" :disabled="data.id === library.active_summary?.id" @click="library.activate(data.id)"><IconCheck :size="16" /></Button>
            <Button size="small" text :aria-label="`Duplicate ${data.name}`" :disabled="library.is_read_only || library.is_busy" @click="void library.duplicate({ machine_id: data.id, name: `Copy of ${data.name}` })"><IconCopy :size="16" /></Button>
            <Button size="small" text severity="danger" :aria-label="`Delete ${data.name}`" :disabled="library.is_read_only || library.is_busy" @click="ask_removal(data.id)"><IconTrash :size="16" /></Button>
          </span>
        </template>
      </Column>
    </DataTable>
    <NewMachineDialog v-model:visible="is_choosing" @templates="library.is_picking = true" @created="emit('created')" />
    <TemplatePickerDialog v-model:visible="library.is_picking" @created="emit('created')" />
    <ConfirmDeleteDialog :name="doomed?.name ?? null" @cancel="doomed = null" @confirm="void remove()" />
  </section>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconCheck, IconCopy, IconPlugConnectedX, IconPlus, IconRefresh, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Column from 'primevue/column';
import DataTable from 'primevue/datatable';
import Tag from 'primevue/tag';
import { computed, ref } from 'vue';

// Ours
import type { MachineSummary } from '@shared-types/generated';
import { local_time, words } from '../../format/words';
import { is_delete_confirmed } from './confirm_delete';
import { use_definition_library_store } from '../../stores/definition_library';
import NewMachineDialog from '../wizard/NewMachineDialog.vue';
import ConfirmDeleteDialog from './ConfirmDeleteDialog.vue';
import TemplatePickerDialog from './TemplatePickerDialog.vue';

const emit = defineEmits<{ created: [] }>();
const library = use_definition_library_store();
const is_choosing = ref(false);
const doomed = ref<MachineSummary | null>(null);
const rows = computed(() => [...library.summaries]);

/** Asks before deleting, unless this viewer switched confirmations off. */
function ask_removal(machine_id: string): void {
    const found = library.summaries.find(item => item.id === machine_id) ?? null;
    if (is_delete_confirmed()) {
        doomed.value = found;
    } else if (found !== null) {
        void library.remove(found.id);
    }
}

/** Deletes the machine the dialog asks about. */
async function remove(): Promise<void> {
    const target = doomed.value;
    doomed.value = null;
    if (target !== null) {
        await library.remove(target.id);
    }
}
</script>

<style>
.library__head { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
.library__banner, .library__error { display: flex; align-items: center; gap: 0.4rem; color: var(--p-orange-400); }
.library__empty { color: var(--p-text-muted-color); }
.library__tag { margin-left: 0.5rem; }
.library__actions { display: inline-flex; gap: 0.15rem; }
</style>
