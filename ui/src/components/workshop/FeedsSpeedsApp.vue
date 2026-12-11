<template>
  <section class="fs" aria-label="Feeds and speeds calculator" data-testid="feeds-app">
    <label>Cutter diameter (mm) <InputNumber v-model="input.diameter_mm" :min-fraction-digits="0" :max-fraction-digits="3" input-id="fs-d" /></label>
    <label>Flutes <InputNumber v-model="input.flutes" :min="1" :max="12" input-id="fs-z" /></label>
    <label>Surface speed (m/min) <InputNumber v-model="input.surface_speed_m_min" :min="1" input-id="fs-vc" /></label>
    <label>Chip load per tooth (mm) <InputNumber v-model="input.chip_load_mm" :min-fraction-digits="0" :max-fraction-digits="4" input-id="fs-fz" /></label>
    <p v-if="result !== null" role="status" data-testid="feeds-result">Spindle {{ result.rpm }} rpm, feed {{ result.feed_mm_min }} mm/min.</p>
    <p v-else role="status">Enter positive numbers in every field.</p>
    <p class="fs__note">Starting values only: check them against the cutter maker's table.</p>
  </section>
</template>

<script setup lang="ts">
// External
import InputNumber from 'primevue/inputnumber';
import { computed, reactive } from 'vue';

// Ours
import { feeds_and_speeds } from '../../workshop/feeds_speeds';

const input = reactive({ diameter_mm: 6, flutes: 2, surface_speed_m_min: 100, chip_load_mm: 0.05 });
const result = computed(() => feeds_and_speeds(input));
</script>

<style scoped>
.fs { display: grid; gap: 0.6rem; max-width: 24rem; }
.fs label { display: grid; gap: 0.2rem; font-size: 0.85rem; }
.fs__note { opacity: 0.65; font-size: 0.8rem; margin: 0; }
</style>
