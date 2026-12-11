<template>
  <section v-if="controls.switches.length > 0 || controls.has_laser" class="outputs" aria-label="Outputs" data-testid="control-outputs">
    <div v-for="control in controls.switches" :key="control.name" class="outputs__row" role="group" :aria-label="control.name">
      <span>{{ control.name }}</span>
      <label v-if="control.max_level !== null">S (0 to {{ control.max_level }})
        <input v-model.number="levels[control.name]" type="number" min="0" :max="control.max_level" :data-testid="`output-level-${control.on}`">
      </label>
      <Button size="small" severity="secondary" :label="`On (${control.on})`" :aria-label="`Switch on ${control.name}`" :disabled="disabled" :data-testid="`output-on-${control.on}`" @click="emit('send', switch_on_line(control, levels[control.name] ?? null))" />
      <Button size="small" severity="secondary" :label="`Off (${control.off})`" :aria-label="`Switch off ${control.name}`" :disabled="disabled" :data-testid="`output-off-${control.on}`" @click="emit('send', control.off)" />
    </div>
    <label v-if="controls.has_laser">Laser power scale
      <select :disabled="disabled" data-testid="control-laser-scale" @change="emit('send', laser_scale_line(Number(($event.target as HTMLSelectElement).value)))">
        <option v-for="percent in SCALES" :key="percent" :value="percent" :selected="percent === 100">{{ percent }} %</option>
      </select>
    </label>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { reactive } from 'vue';

// Ours
import { laser_scale_line, switch_on_line } from '../../workshop/config_controls';
import type { ConfigControls } from '../../workshop/config_controls';

/** The outputs the board's configuration declares: spindle, fan, coolant, vacuum, laser. */
defineProps<{ controls: ConfigControls; disabled: boolean }>();
const emit = defineEmits<{ send: [line: string] }>();
const SCALES = [10, 25, 50, 75, 100];
const levels = reactive<Record<string, number | null>>({});
</script>

<style scoped>
.outputs { display: grid; gap: 0.4rem; font-size: 0.85rem; }
.outputs__row { display: flex; flex-wrap: wrap; gap: 0.4rem; align-items: center; }
.outputs__row span { min-width: 7rem; }
.outputs input { width: 5rem; }
</style>
