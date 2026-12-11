<template>
  <details class="checklist" data-testid="control-checklist">
    <summary>Job setup: {{ lines.filter(line => line.is_ok).length }} of {{ lines.length }} in order</summary>
    <ul>
      <li v-for="line in lines" :key="line.key" :data-ok="line.is_ok" :data-testid="`check-${line.key}`"><span aria-hidden="true">{{ line.is_ok ? '✓' : '○' }}</span> {{ line.text }}</li>
    </ul>
    <p>Advisory only: nothing here stops you from starting.</p>
  </details>
</template>

<script setup lang="ts">
// Ours
import type { CheckLine } from '../../workshop/job_checklist';

/** The list before a job. */
defineProps<{ lines: CheckLine[] }>();
</script>

<style scoped>
.checklist { font-size: 0.85rem; }
.checklist ul { list-style: none; margin: 0.3rem 0; padding: 0; display: grid; gap: 0.2rem; }
.checklist li[data-ok='false'] { color: #ffcc80; }
.checklist p { opacity: 0.7; margin: 0; }
</style>
