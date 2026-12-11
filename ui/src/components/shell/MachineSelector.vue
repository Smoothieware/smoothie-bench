<template>
  <span class="machine-selector">
    <Select
      :model-value="selected_id" :options="options" option-label="name" option-value="id"
      :disabled="options.length === 0 || (!is_simulation && session.session?.kind === 'replay')"
      size="small" :placeholder="is_simulation ? 'No session selected' : 'No machine selected'"
      :aria-label="is_simulation ? 'Simulation session' : 'Active machine'" data-testid="machine-selector"
      @update:model-value="choose"
    />
  </span>
</template>

<script setup lang="ts">
// External
import Select from 'primevue/select';
import { useToast } from 'primevue/usetoast';
import { computed, onMounted } from 'vue';
import { useRoute, useRouter } from 'vue-router';

// Ours
import { use_definition_library_store } from '../../stores/definition_library';
import { use_session_store } from '../../stores/session';
import { use_ui_preferences_store } from '../../stores/ui_preferences';

const library = use_definition_library_store();
const session = use_session_store();
const preferences = use_ui_preferences_store();
const route = useRoute();
const router = useRouter();
const is_simulation = computed(() => route.name === 'simulation');
const selected_id = computed(() => is_simulation.value ? session.session?.id ?? null : library.active_summary?.id ?? null);
const options = computed(() => {
    if (!is_simulation.value) return [...library.summaries];
    const names = new Map(library.summaries.map(machine => [machine.id, machine.name]));
    return session.sessions.map(item => {
        const name = names.get(item.machine_id) ?? item.machine_id;
        const label = item.kind === 'replay' ? `${name} (replay · ${item.id})` : name;
        return { id: item.id, name: label };
    });
});

const toast = useToast();

/** Opens a selected simulator session or chooses the machine to edit on the other pages. */
async function choose(id: string): Promise<void> {
    if (is_simulation.value) {
        const failed = await router.push({ name: 'simulation', params: { session_id: id } });
        if (!failed) preferences.update({ selected_session_id: id });
    } else if (library.activate(id)) {
        toast.add({ severity: 'info', summary: `Working on ${library.active_summary?.name}`, life: 3000 });
    }
}

onMounted(() => void library.refresh());
</script>
