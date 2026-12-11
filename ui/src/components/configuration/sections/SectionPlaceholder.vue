<template>
  <section class="section-placeholder" data-testid="section-placeholder">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <p><IconBarrierBlock :size="16" /> The editor of this section is not built yet.</p>
  </section>
</template>

<script setup lang="ts">
// External
import { IconBarrierBlock } from '@tabler/icons-vue';
import type { Component } from 'vue';

/** Which section stands here. */
defineProps<{ label: string; icon: Component }>();
</script>

<style scoped>
.section-placeholder h2, .section-placeholder p { display: flex; align-items: center; gap: 0.5rem; }
.section-placeholder p { color: var(--p-text-muted-color); }
</style>
