<template>
  <div v-if="rows.length > 0" class="recent" role="group" aria-label="Recent machines" data-testid="recent-machines">
    <span>Recent</span>
    <button v-for="row in rows" :key="row.item_id" type="button" :disabled="is_linking" :data-testid="`recent-machine-${row.item_id}`" @click="choose(row.item_id)">{{ row.name }} · {{ row.bench }} · {{ row.is_on ? 'on' : 'off' }}</button>
    <span v-if="problem !== ''" role="alert">{{ problem }}</span>
  </div>
</template>

<script setup lang="ts">
// External
import { computed, onMounted, ref } from 'vue';

// Ours
import { use_workshop_recents } from '../../stores/workshop_recents';
import { use_workshop_store } from '../../stores/workshop';
import { bench_label, link_device } from '../../workshop/device_link';
import { machines } from '../../workshop/links';

/** Machines this laptop controlled before. Choosing one pins the laptop to it and sends it nothing. */
const props = defineProps<{ device: string; current: string | null }>();
const store = use_workshop_store();
const recents = use_workshop_recents();
const is_linking = ref(false);
const problem = ref('');
const rows = computed(() => {
    const present = store.workshop === null ? [] : machines(store.workshop);
    return recents.recent('machines', props.device).flatMap(entry => {
        const item = present.find(candidate => candidate.item_id === entry.id);
        return item === undefined || item.item_id === props.current ? [] : [{ item_id: item.item_id, name: item.name, bench: bench_label(store.workshop, item), is_on: item.state.powered }];
    });
});
/** Pins the laptop to the machine. */
async function choose(item_id: string): Promise<void> {
    is_linking.value = true;
    problem.value = await link_device(store, props.device, item_id);
    is_linking.value = false;
}
onMounted(() => { void recents.load(); });
</script>

<style scoped>
.recent { display: flex; flex-wrap: wrap; gap: 0.3rem 0.6rem; align-items: center; font-size: 0.9rem; }
.recent button { background: transparent; border: 1px solid #59608a; color: inherit; font: inherit; padding: 0.2rem 0.5rem; cursor: pointer; overflow-wrap: anywhere; }
</style>
