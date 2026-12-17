<template>
  <template v-if="pendant !== null && machine !== null">
    <Button v-if="!is_open" class="machine-pendant" size="small" data-testid="machine-pendant-open" :aria-label="`Open ${pendant.name}`" @click="is_open = true">
      <IconDeviceRemote :size="18" aria-hidden="true" /> Pendant
    </Button>
    <PendantPanel v-else :key="device_key" :name="pendant.name" :item_id="pendant.item_id" :machine_name="machine.name" :board="board" is_clear @close="is_open = false" />
  </template>
</template>

<script setup lang="ts">
// External
import { IconDeviceRemote } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, onMounted, ref } from 'vue';

// Ours
import type { Item } from '@shared-types/generated';
import { use_device_board } from '../../workshop/use_device_board';
import PendantPanel from './PendantPanel.vue';
import { use_workshop_store } from '../../stores/workshop';
import { pendant_for } from '../../workshop/links';

/** Inputs. */
interface Props {
    /** Only the workshop item that owns this live session's primary board. */
    machine: Item | null;
    session_id: string;
}
const props = defineProps<Props>();
const store = use_workshop_store();
const is_open = ref(false);


const machine = computed(() => props.machine);
const pendant = computed(() => {
    const shop = store.workshop;
    if (shop === null || machine.value === null) return null;
    return pendant_for(shop, machine.value.item_id) ?? null;
});

onMounted(() => { void store.load(); });
const { board, key: device_key } = use_device_board({
    session: () => props.session_id,
    device: () => pendant.value?.item_id,
    target: () => is_open.value && pendant.value !== null ? machine.value : null,
});
</script>

<style scoped>
.machine-pendant { position: fixed; right: 1rem; bottom: 3rem; z-index: 12; gap: 0.35rem; }
</style>
