<template>
  <template v-if="pendant !== null && machine !== null">
    <Button v-if="!is_open" class="machine-pendant" size="small" data-testid="machine-pendant-open" :aria-label="`Open ${pendant.name}`" @click="is_open = true">
      <IconDeviceRemote :size="18" aria-hidden="true" /> Pendant
    </Button>
    <PendantPanel v-else :name="pendant.name" :item_id="pendant.item_id" :machine_name="machine.name" :board="board" is_clear @close="is_open = false" />
  </template>
</template>

<script setup lang="ts">
// External
import { IconDeviceRemote } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, onMounted, ref, watch } from 'vue';

// Ours
import type { BoardView } from '@shared-types/generated';
import PendantPanel from './PendantPanel.vue';
import { use_workshop_store } from '../../stores/workshop';
import { resolve_link } from '../../workshop/links';

/** Inputs. */
interface Props {
    /** The machine definition shown in the machine view. */
    machine_id: string;
}
const props = defineProps<Props>();
const store = use_workshop_store();
const is_open = ref(false);
const board = ref<BoardView | null>(null);

const machine = computed(() => store.items.find(item => item.location !== 'trash' && typeof item.kind !== 'string' && 'machine' in item.kind && item.kind.machine.machine_id === props.machine_id) ?? null);
const pendant = computed(() => {
    const shop = store.workshop;
    if (shop === null || machine.value === null) return null;
    return store.items.find(item => item.kind === 'pendant' && item.location !== 'trash' && resolve_link(shop, item)?.item_id === machine.value?.item_id) ?? null;
});

onMounted(() => { void store.load(); });
watch(() => (is_open.value ? machine.value?.item_id ?? null : null), async item_id => {
    board.value = null;
    const kind = machine.value?.kind;
    if (item_id === null || kind === undefined || typeof kind === 'string' || !('machine' in kind)) return;
    const board_id = kind.machine.board_ids[0];
    const found = board_id === undefined ? null : await store.find_board(board_id);
    if (machine.value?.item_id === item_id) board.value = found;
});
</script>

<style scoped>
.machine-pendant { position: fixed; right: 1rem; bottom: 3rem; z-index: 12; gap: 0.35rem; }
</style>
