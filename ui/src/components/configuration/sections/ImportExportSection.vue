<template>
  <section data-testid="import-export-section">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <p v-if="transfer.message" role="status" data-testid="transfer-message">{{ transfer.message }}</p>
    <ExportCard />
    <ImportCard />
    <TemplateCard />
  </section>
</template>

<script setup lang="ts">
// External
import type { Component } from 'vue';

// Ours
import { use_machine_transfer_store } from '../../../stores/machine_transfer';
import ExportCard from '../import_export/ExportCard.vue';
import ImportCard from '../import_export/ImportCard.vue';
import TemplateCard from '../import_export/TemplateCard.vue';

/** Export, import and templates. */
defineProps<{ label: string; icon: Component }>();

const transfer = use_machine_transfer_store();
</script>

<style scoped>
h2 { display: flex; align-items: center; gap: 0.5rem; }
section { display: flex; flex-direction: column; gap: 1rem; }
</style>
