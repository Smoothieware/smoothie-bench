<template>
  <section class="signals" aria-labelledby="signals-heading" data-testid="signals-panel">
    <h3 id="signals-heading">Pins and outputs</h3>
    <table v-if="machine">
      <tbody>
        <tr v-for="input in machine.inputs" :key="`i-${input.board_id}-${input.input_id}`">
          <th scope="row">{{ input.input_id }}</th><td>{{ input.board_id }}{{ input.pin === null ? '' : `, pin ${input.pin}` }}</td>
          <td>input {{ input.level ? 'high' : 'low' }}{{ input.active ? ', active' : '' }}</td>
        </tr>
        <tr v-for="device in machine.peripherals" :key="`p-${device.peripheral_id}`">
          <th scope="row">{{ device.peripheral_id }}</th><td>{{ device.kind }}</td><td>output {{ device.is_on ? 'on' : 'off' }}, {{ device.value }}</td>
        </tr>
      </tbody>
    </table>
    <p v-for="board in boards" :key="board.board_id">{{ board.board_id }} declares: {{ board.declared.pins.join(', ') || 'no pins yet' }}</p>
  </section>
  <section class="signals" aria-labelledby="events-heading" data-testid="events-panel">
    <h3 id="events-heading">Events</h3>
    <p v-if="events.length === 0">Nothing has switched since this page opened.</p>
    <ol v-else reversed><li v-for="event in [...events].reverse()" :key="event.key">{{ event.text }}</li></ol>
  </section>
</template>

<script setup lang="ts">
// External
import { computed, ref, watch } from 'vue';
import type { Snapshot } from '@shared-types/generated';

// Ours
import { signal_changes } from '../format/signal_changes';

/** What the pins and outputs are doing, and what has switched while this page was open. */
const props = defineProps<{ snapshot: Snapshot | null }>();
const machine = computed(() => props.snapshot?.machine ?? null);
const boards = computed(() => props.snapshot?.session.boards ?? []);
const events = ref<{ key: number; text: string }[]>([]);
let count = 0;

watch(() => props.snapshot, (next, previous) => {
    if (!next || !previous) return;
    if (next.machine_id !== previous.machine_id) events.value = [];
    const changes = signal_changes(previous, next).map(text => ({ key: count += 1, text }));
    if (changes.length > 0) events.value = [...events.value, ...changes].slice(-100);
});
</script>

<style scoped>
.signals { margin-block: .75rem; }
.signals th, .signals td { text-align: left; padding: 0 .5rem 0 0; font-weight: normal; }
.signals ol { max-height: 12rem; overflow: auto; }
</style>
