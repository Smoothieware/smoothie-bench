<template>
  <div class="stop-device" data-testid="stop-device">
    <Button v-if="is_estop" size="small" severity="danger" label="Press the stop button" data-testid="device-stop" @click="press('stop')" />
    <Button v-else-if="is_strip" size="small" severity="danger" label="Switch the strip off" data-testid="device-cut" @click="cut_power" />
    <template v-else>
      <Button size="small" label="Press the pedal (pause)" data-testid="device-pause" @click="press('pause')" />
      <Button size="small" severity="secondary" label="Release (resume)" data-testid="device-resume" @click="press('resume')" />
    </template>
    <p>{{ is_strip ? 'Switches off' : 'Acts on' }} the switched-on machines of the nearest bench that has one. A software command, not a wired safety circuit.</p>
    <p role="status" data-testid="device-note">{{ note }}</p>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, ref } from 'vue';

// Ours
import type { Item } from '@shared-types/generated';
import { use_services } from '../../services';
import { bench_sound } from '../../sound';
import { use_workshop_store } from '../../stores/workshop';
import { is_power_strip, pause_all, powered_boards, reached_by, stop_all } from '../../workshop/stop_all';

/** Inputs. */
interface Props {
    /** The stop box, pedal or power strip. */
    device: Item;
}
const props = defineProps<Props>();

const services = use_services();
const store = use_workshop_store();
const is_estop = computed(() => props.device.catalogue_id === 'estop_box');
const is_strip = computed(() => is_power_strip(props.device));
const note = ref('');
const reached = (): Item[] => reached_by(store.items, (store.workshop?.slots ?? []).map(slot => slot.slot_id), props.device);

/** Cuts the power: parts are kept and boards stopped as when each machine is switched off by hand. */
async function cut_power(): Promise<void> {
    bench_sound.play('relay');
    const machines = reached();
    for (const machine of machines) await store.set_power(machine.item_id, false);
    const left = machines.filter(machine => store.workshop?.items[machine.item_id]?.state.powered).length;
    note.value = machines.length === 0 ? 'No switched-on machine in reach.'
        : left > 0 ? `${left} machine${left === 1 ? '' : 's'} stayed on; see the message above.`
            : `Switched off ${machines.length} machine${machines.length === 1 ? '' : 's'}.`;
}

async function press(action: 'stop' | 'pause' | 'resume'): Promise<void> {
    bench_sound.play(action === 'stop' ? 'emergency' : action);
    const listed = await services.boards.list();
    if (!listed.is_ok) { note.value = listed.error.message; return; }
    const boards = powered_boards(reached(), listed.value.items);
    if (boards.length === 0) { note.value = 'No switched-on machine in reach. Put the device on a bench or its pegboard.'; return; }
    note.value = action === 'stop' ? await stop_all(services.board_control, boards) : await pause_all(services.board_control, boards, action === 'pause');
}
</script>

<style scoped>
.stop-device { display: grid; gap: 0.35rem; }
.stop-device p { margin: 0; opacity: 0.8; }
</style>
