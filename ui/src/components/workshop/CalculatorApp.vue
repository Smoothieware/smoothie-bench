<template>
  <section class="calc" aria-label="Calculator" data-testid="calculator-app">
    <label for="calc-line">Type a sum (+ - * / ^ % brackets, pi, sqrt, sin, cos in degrees)</label>
    <input id="calc-line" v-model="line" type="text" autocomplete="off" data-testid="calculator-line" @keydown.enter.stop="keep" />
    <output class="calc__result" data-testid="calculator-result" aria-live="polite">{{ shown }}</output>
    <ol class="calc__log" data-testid="calculator-log">
      <li v-for="(entry, index) in log" :key="index">{{ entry }}</li>
    </ol>
  </section>
</template>

<script setup lang="ts">
// External
import { computed, ref } from 'vue';
// Ours
import { calculate } from '../../workshop/calculator';

const line = ref('');
const log = ref<string[]>([]);
const result = computed(() => calculate(line.value));
const shown = computed(() => (line.value.trim() === '' ? '' : String(result.value)));

function keep(): void {
    if (typeof result.value === 'number') log.value = [`${line.value} = ${result.value}`, ...log.value].slice(0, 12);
}
</script>

<style scoped>
.calc { display: grid; gap: 0.4rem; }
.calc input { background: #14161a; color: inherit; border: 1px solid #444a55; border-radius: 6px; padding: 0.5rem; font-family: monospace; }
.calc__result { font-size: 1.4rem; font-family: monospace; min-height: 1.8rem; }
.calc__log { margin: 0; padding-left: 1.2rem; opacity: 0.8; font-family: monospace; }
</style>
