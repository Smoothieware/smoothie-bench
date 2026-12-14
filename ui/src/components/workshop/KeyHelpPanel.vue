<template>
  <aside class="keys" role="dialog" aria-label="Keyboard shortcuts" data-testid="workshop-help">
    <strong>Keyboard</strong>
    <dl><template v-for="[keys, what] in KEY_HELP" :key="keys"><dt>{{ keys }}</dt><dd>{{ what }}</dd></template></dl>
  </aside>
</template>

<script setup lang="ts">
// Ours
import { KEY_HELP } from '../../workshop/keyboard';
</script>

<style scoped>
.keys { position: absolute; left: 50%; top: 6.25rem; transform: translateX(-50%); background: rgba(34, 37, 44, 0.96); padding: 0.75rem 1rem; border-radius: 8px; z-index: 6; }
.keys dl { display: grid; grid-template-columns: auto 1fr; gap: 0.2rem 1rem; margin: 0.4rem 0 0; }
.keys dt { font-weight: 600; }
.keys dd { margin: 0; opacity: 0.8; }
</style>
