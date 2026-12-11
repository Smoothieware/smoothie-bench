<template>
  <section class="zero" aria-label="Work zero and probing" data-testid="control-zero">
    <label>Coordinate system
      <select v-model.number="system" :disabled="disabled" data-testid="wcs-select" @change="emit('send', select_line(system))">
        <option v-for="value in COORDINATE_SYSTEMS" :key="value" :value="value">G{{ value }}</option>
      </select>
    </label>
    <div class="zero__row" role="group" aria-label="Work zero">
      <Button size="small" severity="secondary" label="Zero X Y here" :disabled="disabled" data-testid="control-zero-xy" @click="emit('send', zero_line(system, 'X0 Y0'))" />
      <Button size="small" severity="secondary" label="Zero Z here" :disabled="disabled" data-testid="control-zero-z" @click="emit('send', zero_line(system, 'Z0'))" />
      <Button size="small" severity="secondary" label="Go to X0 Y0" title="Rapid move at the present height" :disabled="disabled" data-testid="control-go-zero" @click="emit('send', GO_XY_ZERO)" />
    </div>
    <details>
      <summary>Probe routines</summary>
      <p class="zero__hint">Needs a probe on the machine and a probe input in the board's configuration. The tool must start clear of the stock; each routine gives up after the travel and the board then raises an error. The desktop mill probes with a 1 mm radius ball: enter 1 below, or the zero ends up 1 mm off. For Corner, start below the top, outside the corner and less than 10 mm from both faces.</p>
      <div class="zero__fields">
        <label>Travel (mm)<input v-model.number="travel" type="number" min="1" max="200" data-testid="probe-travel"></label>
        <label>Feed (mm/min)<input v-model.number="feed" type="number" min="1" max="1000"></label>
        <label>Retract (mm)<input v-model.number="retract" type="number" min="0" max="50" data-testid="probe-retract"></label>
        <label>Plate thickness or tool radius (mm)<input v-model.number="offset" type="number" min="0" max="100" data-testid="probe-offset"></label>
      </div>
      <div class="zero__row" role="group" aria-label="Routines">
        <Button size="small" severity="secondary" label="Touch plate Z" :disabled="disabled" data-testid="probe-z" @click="run(z_plate_routine(setup))" />
        <Button size="small" severity="secondary" label="Corner (X+ Y+)" :disabled="disabled" data-testid="probe-corner" @click="run(corner_routine(setup))" />
        <Button size="small" severity="secondary" label="Edge X+" :disabled="disabled" @click="run(edge_routine(setup, 'X', 1))" />
        <Button size="small" severity="secondary" label="Edge Y+" :disabled="disabled" @click="run(edge_routine(setup, 'Y', 1))" />
      </div>
      <p class="zero__hint">{{ centre_note() }}</p>
    </details>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, ref } from 'vue';

// Ours
import { GO_XY_ZERO } from '../../workshop/control_commands';
import { COORDINATE_SYSTEMS, centre_note, corner_routine, edge_routine, select_line, z_plate_routine, zero_line } from '../../workshop/probe_routines';
import type { ProbeSetup } from '../../workshop/probe_routines';

/** Work zero in a chosen coordinate system, and the probe routines that set it. */
defineProps<{ disabled: boolean }>();
const emit = defineEmits<{ send: [line: string] }>();
const system = ref<number>(54);
const travel = ref(20);
const feed = ref(50);
const retract = ref(3);
const offset = ref(0);
const setup = computed<ProbeSetup>(() => ({ travel_mm: travel.value, feed_mm_min: feed.value, retract_mm: retract.value, offset_mm: offset.value, system: system.value }));

/** Sends the lines of a routine in order. */
function run(lines: string[]): void {
    lines.forEach(line => emit('send', line));
}
</script>

<style scoped>
.zero { display: grid; gap: 0.4rem; font-size: 0.85rem; }
.zero__row { display: flex; gap: 0.4rem; flex-wrap: wrap; }
.zero__fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0.3rem; }
.zero__fields input { width: 100%; }
.zero__hint { opacity: 0.7; margin: 0.3rem 0 0; }
</style>
