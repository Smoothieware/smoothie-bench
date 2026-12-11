<template>
  <form class="numbers" :aria-label="`Exact place of ${name}`" @submit.prevent="apply">
    <label>X mm<input v-model.number="x" type="number" step="0.1" :data-testid="`exact-x-${item_id}`" /></label>
    <label>Y mm<input v-model.number="y" type="number" step="0.1" :data-testid="`exact-y-${item_id}`" /></label>
    <label>Angle<input v-model.number="deg" type="number" step="1" :data-testid="`exact-deg-${item_id}`" /></label>
    <Button type="submit" size="small" severity="secondary" label="Set" :data-testid="`exact-set-${item_id}`" />
  </form>
</template>

<script setup lang="ts">
// Libraries
import { ref, watch } from 'vue';
import Button from 'primevue/button';

// Ours
import { step_to } from '../../workshop/placement';
import type { PlacementStep } from '../../workshop/placement';
import type { Item } from '@shared-types/generated';

/** Typed offsets from where the machine put a stock. */
const props = defineProps<{ item_id: string; name: string; placed: Item['state']['table_placement'] }>();
const emit = defineEmits<{ place: [step: PlacementStep] }>();

const x = ref(0);
const y = ref(0);
const deg = ref(0);
// Watch the numbers, not the object: a state refresh must not wipe what is being typed.
watch(() => props.placed?.shift_x_mm ?? 0, value => { x.value = Number(value.toFixed(3)); }, { immediate: true });
watch(() => props.placed?.shift_y_mm ?? 0, value => { y.value = Number(value.toFixed(3)); }, { immediate: true });
watch(() => props.placed?.turn_deg ?? 0, value => { deg.value = Number(value.toFixed(3)); }, { immediate: true });

function apply(): void {
    const step = step_to(props.placed, x.value, y.value, deg.value);
    if (step !== null) emit('place', step);
}
</script>

<style scoped>
.numbers { display: flex; flex-wrap: wrap; gap: 0.35rem; align-items: end; }
.numbers label { display: grid; font-size: 0.8rem; }
.numbers input { width: 4.5rem; }
</style>
