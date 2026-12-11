<template>
  <ul class="capabilities" data-testid="capabilities">
    <li v-for="entry in entries" :key="entry.label">
      <router-link :to="`/configuration/${entry.section_id}`">{{ entry.label }}</router-link>
      <strong>{{ entry.count }}</strong>
      <small>{{ entry.detail }}</small>
    </li>
  </ul>
</template>

<script setup lang="ts">
// Ours
import type { Capability } from './overview_facts';

/** Counts of what the machine has. */
defineProps<{ entries: readonly Capability[] }>();
</script>

<style scoped>
.capabilities { display: grid; grid-template-columns: repeat(auto-fill, minmax(10rem, 1fr)); gap: 0.75rem; padding: 0; list-style: none; }
.capabilities li { display: flex; flex-direction: column; gap: 0.25rem; padding: 0.75rem; border: 1px solid var(--p-content-border-color); border-radius: var(--p-content-border-radius); }
.capabilities strong { font-size: 1.5rem; }
.capabilities small { color: var(--p-text-muted-color); overflow-wrap: anywhere; }
</style>
