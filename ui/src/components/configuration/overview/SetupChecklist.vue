<template>
  <ul class="checklist" data-testid="setup-checklist">
    <li v-for="item in items" :key="item.item_id" :data-testid="`check-${item.item_id}`" :data-done="item.is_done">
      <component :is="item.is_done ? IconCircleCheck : IconCircleDashed" :size="18" aria-hidden="true" />
      <router-link :to="`/configuration/${item.section_id}`">{{ item.label }}</router-link>
      <small>{{ item.is_done ? 'done' : 'to do' }}</small>
    </li>
  </ul>
</template>

<script setup lang="ts">
// External
import { IconCircleCheck, IconCircleDashed } from '@tabler/icons-vue';

// Ours
import type { ChecklistItem } from './overview_facts';

/** What is left to set up; each line opens its section. */
defineProps<{ items: readonly ChecklistItem[] }>();
</script>

<style scoped>
.checklist { display: flex; flex-direction: column; gap: 0.5rem; padding: 0; list-style: none; }
.checklist li { display: flex; align-items: center; gap: 0.5rem; }
.checklist small { color: var(--p-text-muted-color); }
</style>
