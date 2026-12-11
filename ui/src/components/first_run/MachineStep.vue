<template>
  <div data-testid="machine-step">
    <p v-if="library.summaries.length > 0">
      You have {{ library.summaries.length }} machine(s). Continue, or add another from a template.
    </p>
    <p v-if="library.error_message" role="alert">{{ library.error_message }}</p>
    <form class="machine-step" @submit.prevent="void create()">
      <label for="first-template">Template</label>
      <Select v-model="template_id" input-id="first-template" :options="[...library.templates]" option-label="name" option-value="template_id" />
      <p v-if="description" class="machine-step__wide">{{ description }}</p>
      <label for="first-machine-name">Name</label>
      <InputText id="first-machine-name" v-model="name" />
      <div class="machine-step__wide">
        <Button type="submit" label="Create the machine" :loading="library.is_busy" :disabled="!template_id || !name.trim()" data-testid="first-create-machine" />
      </div>
    </form>
    <p>
      <a :href="wizard_route" target="_blank" rel="noopener">Open guided wizard</a>
      · <a href="/configuration/machines" target="_blank" rel="noopener">Open expert editor</a>
    </p>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import Select from 'primevue/select';
import { computed, ref } from 'vue';

// Ours
import { use_definition_library_store } from '../../stores/definition_library';
import { NEW_DESIGN } from '../../stores/wizard_design';

/** A first machine from a template; the 3-axis mill is offered first. */
const DEFAULT_TEMPLATE = 'mill_3axis_300';
const wizard_route = `/configuration/wizard/${NEW_DESIGN}/purpose`;
const emit = defineEmits<{ created: [machine_id: string] }>();
const library = use_definition_library_store();
const template_id = ref(DEFAULT_TEMPLATE);
const name = ref('My machine');
const description = computed(() => library.templates.find(item => item.template_id === template_id.value)?.description ?? '');

/** Creates the machine; a refusal is shown by the library's message. */
async function create(): Promise<void> {
    const id = await library.create_from_template({
        template_id: template_id.value, name: name.value.trim(), create_board: false,
    });
    if (id !== null) emit('created', id);
}
</script>

<style scoped>
.machine-step { display: grid; grid-template-columns: minmax(8rem, 1fr) 2fr; gap: 0.6rem; align-items: center; max-width: 34rem; }
.machine-step__wide { grid-column: 1 / -1; margin: 0; }
</style>
