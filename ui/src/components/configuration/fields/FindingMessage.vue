<template>
  <ul :id="id" class="finding-message" aria-live="polite">
    <li v-for="finding in findings" :key="`${finding.code}${finding.path}`" :class="`finding-message--${finding.severity}`">
      <component :is="icon_of(finding.severity)" :size="14" />
      <span>{{ finding.message }}<template v-if="finding.suggestion"> {{ finding.suggestion }}</template> <small>{{ finding.code }}</small></span>
    </li>
  </ul>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconCircleX, IconInfoCircle } from '@tabler/icons-vue';
import type { Component } from 'vue';

// Ours
import type { DefinitionFinding } from '@shared-types/generated';

/** The findings to show under a field. */
defineProps<{ id?: string; findings: readonly DefinitionFinding[] }>();

/** The icon of a severity. */
function icon_of(severity: string): Component {
    if (severity === 'error') return IconCircleX;
    return severity === 'warning' ? IconAlertTriangle : IconInfoCircle;
}
</script>

<style scoped>
.finding-message { margin: 0; padding: 0; list-style: none; font-size: 0.8rem; }
.finding-message li { display: flex; gap: 0.3rem; align-items: baseline; }
.finding-message--error { color: var(--p-red-400); }
.finding-message--warning { color: var(--p-orange-400); }
</style>
