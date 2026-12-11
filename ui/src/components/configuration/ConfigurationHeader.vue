<template>
  <header class="builder-head">
    <InputText
      :model-value="editor.definition?.name ?? ''" :disabled="!editor.is_editable" aria-label="Machine name"
      data-testid="machine-name" data-field-path="/name" size="small" @update:model-value="rename"
    />
    <span class="builder-head__state" role="status" data-testid="editor-state">
      <component :is="state.icon" :size="16" /> {{ state.text }}
    </span>
    <Button size="small" text aria-label="Undo" data-testid="undo" :disabled="!editor.can_undo" @click="editor.undo()"><IconArrowBackUp :size="16" /></Button>
    <Button size="small" text aria-label="Redo" data-testid="redo" :disabled="!editor.can_redo" @click="editor.redo()"><IconArrowForwardUp :size="16" /></Button>
    <Button size="small" data-testid="save" :disabled="!editor.is_editable || !editor.is_dirty" @click="void editor.save()"><IconDeviceFloppy :size="16" /> Save</Button>
    <Button size="small" text severity="secondary" data-testid="discard" :disabled="!editor.is_editable || !editor.is_dirty" @click="void editor.discard_changes()"><IconRestore :size="16" /> Discard changes</Button>
    <CompatibilitySummaryButton class="builder-head__compat" />
    <RouterLink v-if="editor.definition?.design && !editor.is_dirty" class="p-button p-component p-button-text"
      :to="`/configuration/wizard/${encodeURIComponent(editor.definition.machine_id)}/purpose`">
      Reopen in wizard
    </RouterLink>
    <RouterLink v-else-if="editor.definition && !editor.is_dirty" class="p-button p-component p-button-text"
      :to="`/configuration/wizard/${COPY_DESIGN_PREFIX}${encodeURIComponent(editor.definition.machine_id)}/purpose`">
      Start wizard from this machine
    </RouterLink>
    <Button size="small" text data-testid="transfer-menu" aria-haspopup="menu" aria-controls="transfer-menu-list" :disabled="editor.definition === null" @click="(event: Event) => transfer_menu?.toggle(event)"><IconFileImport :size="16" /> Import / export</Button>
    <Menu id="transfer-menu-list" ref="transfer_menu" :model="transfer_items" popup />
    <Button size="small" text aria-label="Duplicate this machine" :disabled="is_library_blocked" @click="void duplicate()"><IconCopy :size="16" /></Button>
    <Button size="small" text severity="danger" aria-label="Delete this machine" data-testid="delete-machine" :disabled="is_library_blocked || !editor.is_editable" @click="ask_removal"><IconTrash :size="16" /></Button>
    <div v-if="live?.machine_revision != null" class="builder-head__revision">
      <span role="status" data-testid="running-revision">
        Session uses revision {{ live.machine_revision }}.<template v-if="is_older"> Saved revision {{ editor.revision }} is available.</template>
      </span>
      <Button
        v-if="is_older" size="small" text label="Reload saved revision" data-testid="reload-definition"
        :disabled="!can_reload" :loading="is_reloading" @click="void reload()"
      />
      <span v-if="is_older && !can_reload">Pause the session to reload.</span>
    </div>
    <p v-if="issue" class="builder-head__error" role="alert">{{ issue }}</p>
    <p v-if="editor.error_message" class="builder-head__error" role="alert"><IconAlertTriangle :size="16" /> {{ editor.error_message }}</p>
    <ConfirmDeleteDialog :name="doomed_name" @cancel="doomed_name = null" @confirm="void remove()" />
  </header>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconArrowBackUp, IconArrowForwardUp, IconCopy, IconDeviceFloppy, IconFileImport, IconRestore, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import Menu from 'primevue/menu';
import { computed, ref, useTemplateRef } from 'vue';
import { useRouter } from 'vue-router';

// Ours
import { use_services } from '../../services';
import { use_loaded_definition } from '../../composables/use_loaded_definition';
import { use_definition_editor_store } from '../../stores/definition_editor';
import { use_definition_library_store } from '../../stores/definition_library';
import { COPY_DESIGN_PREFIX } from '../../stores/wizard_design';
import CompatibilitySummaryButton from './CompatibilitySummaryButton.vue';
import { is_delete_confirmed } from './confirm_delete';
import ConfirmDeleteDialog from './ConfirmDeleteDialog.vue';
import { EDITOR_STATES } from './editor_states';

const editor = use_definition_editor_store();
const { live, can_reload, is_older, issue, is_reloading, reload } = use_loaded_definition();
const library = use_definition_library_store();
const services = use_services();
const router = useRouter();
const transfer_menu = useTemplateRef<InstanceType<typeof Menu>>('transfer_menu');
/** Downloads of the stored machine, and the way to the full section. */
const transfer_items = computed(() => {
    const machine_id = editor.definition?.machine_id ?? '';
    return [
        { label: 'Download definition (TOML)', url: services.transfer.toml_url(machine_id) },
        { label: 'Download bundle (zip)', url: services.transfer.bundle_url(machine_id, editor.board_id) },
        { label: 'Import, copy or save as template', command: () => void router.push('/configuration/import-export') },
    ];
});
const doomed_name = ref<string | null>(null);
const state = computed(() => EDITOR_STATES[editor.editor_state]);
const is_library_blocked = computed(() => editor.definition === null || library.is_read_only || library.is_busy);

/** Edits the name; saved with the rest of the changes. */
function rename(name: string | undefined): void {
    editor.edit([{ op: 'set', path: '/name', value: name ?? '' }]);
}

/** Copies the stored machine. */
async function duplicate(): Promise<void> {
    const current = editor.definition;
    if (current !== null) {
        await library.duplicate({ machine_id: current.machine_id, name: `Copy of ${current.name}` });
    }
}

/** Asks before deleting, unless this viewer switched confirmations off. */
function ask_removal(): void {
    if (is_delete_confirmed()) {
        doomed_name.value = editor.definition?.name ?? null;
    } else {
        void remove();
    }
}

/** Deletes the machine being shown, with its unsaved edits once it is gone. */
async function remove(): Promise<void> {
    doomed_name.value = null;
    const machine_id = editor.definition?.machine_id;
    if (machine_id !== undefined) {
        await library.remove(machine_id);
        if (!library.summaries.some(item => item.id === machine_id)) {
            await editor.forget_draft(machine_id);
        }
    }
}
</script>

<style scoped>
.builder-head { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; }
.builder-head__state { display: inline-flex; align-items: center; gap: 0.3rem; font-size: 0.85rem; color: var(--p-text-muted-color); }
.builder-head__compat { margin-left: auto; }
.builder-head > :deep(input) { max-width: 100%; }
.builder-head__compat { flex-wrap: wrap; max-width: 100%; }
.builder-head__revision { display: flex; align-items: center; flex-wrap: wrap; gap: 0.5rem; width: 100%; color: var(--p-text-muted-color); font-size: 0.85rem; }
.builder-head__error { display: flex; align-items: center; gap: 0.4rem; width: 100%; margin: 0; color: var(--p-orange-400); }
</style>
