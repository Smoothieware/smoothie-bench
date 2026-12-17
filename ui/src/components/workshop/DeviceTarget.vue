<template>
  <label class="device-target">
    <span>Controls</span>
    <select :value="choice" :disabled="saving" aria-label="Machine this device controls" :data-testid="test_id" @change="change">
      <option value="nearest">Nearest powered machine</option>
      <option v-for="machine in choices" :key="machine.item_id" :value="machine.item_id">
        {{ machine.name }} · {{ bench_label(store.workshop, machine) }} · {{ machine.state.powered ? 'on' : 'off' }}
      </option>
    </select>
    <span v-if="saving" role="status">Linking…</span>
    <span v-else-if="problem" role="alert">{{ problem }}</span>
  </label>
</template>

<script setup lang="ts">
// External
import { computed, ref } from 'vue';

// Ours
import { use_workshop_store } from '../../stores/workshop';
import { bench_label, link_device } from '../../workshop/device_link';
import { machines } from '../../workshop/links';

const props = defineProps<{ device: string; test_id: string }>();
const store = use_workshop_store();
const saving = ref(false);
const problem = ref('');
const choices = computed(() => store.workshop ? machines(store.workshop) : []);
const choice = computed(() => {
    const link = store.workshop?.links.find(candidate => candidate.device === props.device);
    return link?.mode === 'pinned' && choices.value.some(item => item.item_id === link.target) ? link.target : 'nearest';
});

/** Keep controlling the current machine until the workshop accepts the new link. */
async function change(event: Event): Promise<void> {
    const select = event.target as HTMLSelectElement;
    const next = select.value;
    select.value = choice.value ?? 'nearest';
    if (saving.value || next === choice.value) return;
    saving.value = true;
    problem.value = '';
    problem.value = await link_device(store, props.device, next === 'nearest' ? null : next);
    saving.value = false;
}
</script>

<style scoped>
.device-target { display: flex; flex-wrap: wrap; align-items: center; gap: .45rem; min-width: 0; }
.device-target select { font: inherit; max-width: 100%; min-width: 0; color: inherit; background: var(--p-content-background, #252b34); border: 1px solid currentColor; border-radius: .3rem; padding: .3rem; }
.device-target [role="alert"] { flex-basis: 100%; }
</style>
