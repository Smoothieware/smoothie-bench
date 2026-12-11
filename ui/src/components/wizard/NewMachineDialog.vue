<template>
  <Dialog v-model:visible="visible" modal header="New machine" :style="{ width: '31rem' }" :draggable="false">
    <div class="machine-choices">
      <RouterLink class="machine-choice" :to="wizard_route" @click="visible = false">
        <IconWand :size="22" />
        <span><strong>Guided wizard</strong><small>Build a router, laser, printer or plotter with a live preview.</small></span>
      </RouterLink>
      <button class="machine-choice" type="button" data-testid="choose-machine-template" @click="pick_template">
        <IconLayoutGrid :size="22" />
        <span><strong>From a template</strong><small>Start with a working definition and edit its parameters.</small></span>
      </button>
      <button class="machine-choice" type="button" @click="is_naming = true">
        <IconFile :size="22" />
        <span><strong>Empty expert definition</strong><small>Edit the machine fields directly.</small></span>
      </button>
      <form v-if="is_naming" class="machine-choices__name" @submit.prevent="void create_empty()">
        <label for="empty-machine-name">Machine name</label>
        <InputText id="empty-machine-name" v-model="name" maxlength="80" />
        <Button type="submit" label="Create empty machine" :disabled="!name.trim()" :loading="is_creating" />
        <p v-if="error !== null" role="alert">{{ error }}</p>
      </form>
    </div>
  </Dialog>
</template>

<script setup lang="ts">
// External
import { IconFile, IconLayoutGrid, IconWand } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Dialog from 'primevue/dialog';
import InputText from 'primevue/inputtext';
import { ref } from 'vue';

// Ours
import { use_services } from '../../services';
import { use_definition_library_store } from '../../stores/definition_library';
import { NEW_DESIGN } from '../../stores/wizard_design';

const visible = defineModel<boolean>('visible', { required: true });
const emit = defineEmits<{ templates: []; created: [] }>();
const services = use_services();
const library = use_definition_library_store();
const wizard_route = `/configuration/wizard/${NEW_DESIGN}/purpose`;
const is_naming = ref(false);
const is_creating = ref(false);
const name = ref('');
const error = ref<string | null>(null);

/** Opens the existing template picker after closing the mode chooser. */
function pick_template(): void {
    visible.value = false;
    emit('templates');
}

/** Creates an ordinary empty machine in the expert library. */
async function create_empty(): Promise<void> {
    if (is_creating.value || !name.value.trim()) return;
    is_creating.value = true;
    error.value = null;
    try {
        const created = await services.definitions.create_empty(name.value.trim());
        if (!created.is_ok) {
            error.value = created.error.message;
            return;
        }
        await library.refresh();
        library.activate(created.value.machine_id);
        visible.value = false;
        emit('created');
    } finally {
        is_creating.value = false;
    }
}
</script>

<style scoped>
.machine-choices { display: grid; gap: .55rem; }
.machine-choice { display: grid; grid-template-columns: 1.6rem minmax(0, 1fr); align-items: center; gap: .8rem; width: 100%; padding: .8rem; border: 1px solid var(--p-content-border-color); border-radius: .5rem; background: var(--p-content-background); color: inherit; text-align: left; text-decoration: none; font: inherit; cursor: pointer; }
.machine-choice:hover { border-color: var(--p-primary-color); background: var(--p-content-hover-background); }
.machine-choice:focus-visible { outline: 2px solid var(--p-primary-color); outline-offset: 2px; }
.machine-choice strong, .machine-choice small { display: block; }
.machine-choice small { color: var(--p-text-muted-color); margin-top: .25rem; }
.machine-choices__name { display: grid; gap: .45rem; margin-top: .45rem; }
</style>
