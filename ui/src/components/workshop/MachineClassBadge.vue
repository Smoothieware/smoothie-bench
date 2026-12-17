<template>
  <span class="class-badge" :class="`class-badge--${machine_class}`" :title="label" :data-testid="`machine-class-${machine_class}`">
    <IconBuildingFactory2 v-if="machine_class === 'standalone'" :size="14" aria-hidden="true" />
    <IconTable v-else :size="14" aria-hidden="true" />
    <span>{{ label }}</span>
  </span>
</template>

<script setup lang="ts">
// External
import { IconBuildingFactory2, IconTable } from '@tabler/icons-vue';
import { computed } from 'vue';

/** Whether a shop machine sits on a bench ("desktop") or stands on its own table ("standalone"). */
const props = defineProps<{ machine_class: string }>();
const label = computed(() => props.machine_class === 'standalone' ? 'Standalone machine' : 'Desk machine');
</script>

<style scoped>
.class-badge { display: inline-flex; align-items: center; gap: 0.3rem; font-size: 0.75rem; padding: 0.1rem 0.45rem; border-radius: 999px; border: 1px solid currentColor; opacity: 0.85; width: fit-content; }
.class-badge--standalone { color: #e0b46a; }
.class-badge--desktop { color: #7fb8e6; }
</style>
