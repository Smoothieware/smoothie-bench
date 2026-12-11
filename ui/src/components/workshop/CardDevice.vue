<template>
  <div class="card-device" data-testid="card-device">
    <template v-if="machines.length > 0">
      <label>Copy a file to
        <select v-model="chosen" aria-label="Machine to copy to" data-testid="card-machine">
          <option v-for="machine in machines" :key="machine.board_id" :value="machine.board_id">{{ machine.name }}</option>
        </select>
      </label>
      <input type="file" aria-label="Program file to copy" data-testid="card-file" @change="copy">
    </template>
    <p v-else>No machine with a controller board in the workshop.</p>
    <p role="status" data-testid="card-note">{{ note }}</p>
  </div>
</template>

<script setup lang="ts">
// External
import { computed, ref, watch } from 'vue';

// Ours
import { use_services } from '../../services';
import { use_workshop_store } from '../../stores/workshop';

const services = use_services();
const store = use_workshop_store();
const machines = computed(() => store.items.flatMap(item => {
    if (typeof item.location === 'string' && item.location === 'trash') return [];
    const board_id = typeof item.kind !== 'string' && 'machine' in item.kind ? item.kind.machine.board_ids[0] : undefined;
    return board_id === undefined ? [] : [{ board_id, name: item.name }];
}));
const chosen = ref('');
const note = ref('');
watch(machines, list => { if (!list.some(machine => machine.board_id === chosen.value)) chosen.value = list[0]?.board_id ?? ''; }, { immediate: true });

/** Carries the picked file into the program folder of the chosen board's card. */
async function copy(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    if (file === undefined) return;
    const done = await services.sd_cards.upload({ board_id: chosen.value, folder: 'gcode', file, is_overwrite: true });
    note.value = done.is_ok ? `Copied ${file.name} to the card.` : `Copy failed: ${done.error.message}`;
    input.value = '';
}
</script>

<style scoped>
.card-device { display: grid; gap: 0.35rem; }
.card-device p { margin: 0; opacity: 0.8; }
</style>
