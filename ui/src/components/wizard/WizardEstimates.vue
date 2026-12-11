<template>
  <section v-if="estimates.length" class="estimates" aria-label="Design estimates">
    <h3>Design estimates</h3>
    <ul class="estimates__rows">
      <li v-for="estimate in estimates" :key="`${estimate.axis}/${estimate.id}`">
        <div class="estimates__result">
          <strong>{{ estimate.axis ? `${estimate.axis.toUpperCase()} · ` : '' }}{{ estimate.label }}</strong>
          <span v-if="estimate.value !== null">{{ number.format(estimate.value) }} {{ estimate.unit }}</span>
          <span v-else>Unavailable</span>
        </div>
        <p v-if="estimate.unavailable_reason">{{ estimate.unavailable_reason }}</p>
        <details v-if="estimate.formula || estimate.inputs.length || estimate.sources.length || estimate.assumptions.length">
          <summary>Show the math</summary>
          <p v-if="estimate.formula">{{ estimate.formula }}</p>
          <p v-if="estimate.margin !== null">Margin {{ number.format(estimate.margin) }} {{ estimate.unit }}</p>
          <ul v-if="estimate.inputs.length" aria-label="Inputs">
            <li v-for="input in estimate.inputs" :key="input">{{ input }}</li>
          </ul>
          <ul v-if="estimate.assumptions.length" aria-label="Assumptions">
            <li v-for="assumption in estimate.assumptions" :key="assumption">{{ assumption }}</li>
          </ul>
          <ul v-if="estimate.sources.length" aria-label="Sources">
            <li v-for="source in estimate.sources" :key="source">{{ source }}</li>
          </ul>
        </details>
      </li>
    </ul>
  </section>
</template>

<script setup lang="ts">
import type { DesignEstimate } from '@shared-types/generated';

defineProps<{ estimates: DesignEstimate[] }>();
const number = new Intl.NumberFormat(undefined, { maximumSignificantDigits: 5 });
</script>

<style scoped>
.estimates__rows { display: grid; gap: .5rem; list-style: none; padding: 0; }
.estimates__rows > li { border: 1px solid var(--p-content-border-color); border-radius: .4rem; padding: .65rem .75rem; }
.estimates__result { display: flex; flex-wrap: wrap; justify-content: space-between; gap: .25rem .75rem; }
.estimates p, .estimates details { margin: .4rem 0 0; overflow-wrap: anywhere; }
.estimates details > ul { padding-inline-start: 1.3rem; }
.estimates summary { cursor: pointer; }
</style>
