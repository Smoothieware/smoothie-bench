<template>
  <Dialog :visible="name !== null" modal header="Delete machine" :style="{ width: '28rem' }" @update:visible="emit('cancel')">
    <p>Delete <strong>{{ name }}</strong>? Its definition is removed; boards and recordings stay.</p>
    <div class="confirm-delete__actions">
      <Button severity="secondary" label="Cancel" @click="emit('cancel')" />
      <Button severity="danger" label="Delete" data-testid="confirm-delete" @click="emit('confirm')" />
    </div>
  </Dialog>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Dialog from 'primevue/dialog';

/** The machine about to be deleted; null hides the dialog. */
defineProps<{ name: string | null }>();
const emit = defineEmits<{ cancel: []; confirm: [] }>();
</script>

<style scoped>
.confirm-delete__actions { display: flex; justify-content: flex-end; gap: 0.5rem; }
</style>
