<template>
  <ConfirmationDialog
    v-if="host.active" :key="host.active.id" :dialog_id="host.active.id" :request="host.active"
    @answer="host.resolve"
  />
</template>

<script setup lang="ts">
// External
import { defineAsyncComponent } from 'vue';

// Ours
import { use_dialog_host } from '../../stores/dialog_host';

const ConfirmationDialog = defineAsyncComponent(() => import('./ConfirmationDialog.vue'));
const host = use_dialog_host();
</script>
