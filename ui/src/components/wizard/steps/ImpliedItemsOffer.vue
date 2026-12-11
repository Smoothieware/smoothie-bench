<template>
  <div v-if="items.length > 0" class="guided__check" data-testid="implied-offer">
    <Button size="small" outlined :label="`Items your tools usually need (${items.length})`" @click="is_open = true" />
    <ImpliedItemsDialog v-model:visible="is_open" :items="items" :disabled="disabled" @add="id => emit('add', id)" />
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { ref } from 'vue';

// Ours
import type { ImpliedItem } from '../../../composables/implied_items';
import ImpliedItemsDialog from './ImpliedItemsDialog.vue';

/** Button in the Tools step that opens the implied-items dialog while there is something to propose. */
defineProps<{ items: ImpliedItem[]; disabled: boolean }>();
const emit = defineEmits<{ add: [accessory_id: string] }>();
const is_open = ref(false);
</script>
