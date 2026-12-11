<template>
  <dialog ref="panel" class="confirmation" :aria-labelledby="`confirmation-title-${dialog_id}`" @cancel.prevent="emit('answer', dialog_id, false)">
    <h2 :id="`confirmation-title-${dialog_id}`">{{ request.title }}</h2>
    <p>{{ request.message }}</p>
    <div class="confirmation__actions">
      <button type="button" autofocus @click="emit('answer', dialog_id, false)">Cancel</button>
      <button type="button" :class="{ 'confirmation__destructive': request.is_destructive }" @click="emit('answer', dialog_id, true)">{{ request.confirm_label }}</button>
    </div>
  </dialog>
</template>

<script setup lang="ts">
// External
import { onBeforeUnmount, onMounted, useTemplateRef } from 'vue';

// Ours
import type { ConfirmationRequest } from '../../stores/dialog_host';

defineProps<{ dialog_id: number; request: ConfirmationRequest }>();
const emit = defineEmits<{ answer: [id: number, confirmed: boolean] }>();
const panel = useTemplateRef<HTMLDialogElement>('panel');
onMounted(() => panel.value?.showModal());
onBeforeUnmount(() => panel.value?.close());
</script>

<style scoped>
.confirmation { width: min(26rem, calc(100vw - 3rem)); padding: 1.1rem; border: 1px solid #536274; border-radius: 0.55rem; background: #1b1e22; color: #eef2f6; }
.confirmation::backdrop { background: #080b10b3; }
.confirmation h2 { font-size: 1.15rem; margin: 0 0 0.75rem; }
.confirmation p { margin: 0 0 1.1rem; line-height: 1.4; }
.confirmation__actions { display: flex; justify-content: flex-end; gap: 0.5rem; }
.confirmation button { background: #293849; border: 1px solid #71869f; border-radius: 0.3rem; padding: 0.35rem 0.65rem; color: inherit; cursor: pointer; }
.confirmation button.confirmation__destructive { color: #fff0ef; border-color: #b97267; background: #5a2925; }
</style>
