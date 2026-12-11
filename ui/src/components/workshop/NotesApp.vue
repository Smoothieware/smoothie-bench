<template>
  <section class="notes" aria-label="Notes" data-testid="notes-app">
    <label for="notes-text">Notes (kept in this browser)</label>
    <textarea id="notes-text" v-model="text" rows="14" data-testid="notes-text" />
  </section>
</template>

<script setup lang="ts">
// External
import { ref, watch } from 'vue';

const KEY = 'smoothie-bench.workshop.notes';
const text = ref(window.localStorage.getItem(KEY) ?? '');
watch(text, value => window.localStorage.setItem(KEY, value));
</script>

<style scoped>
.notes { display: grid; gap: 0.4rem; }
.notes textarea { width: 100%; background: #14161a; color: inherit; border: 1px solid #444a55; border-radius: 6px; padding: 0.5rem; font-family: monospace; resize: vertical; }
</style>
