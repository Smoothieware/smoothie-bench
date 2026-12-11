<template>
  <Dialog :visible="visible" modal header="Create a board" :style="{ width: '34rem', maxWidth: '95vw' }" @update:visible="close">
    <div v-if="created" data-testid="board-created">
      <p>{{ created }} is created.</p>
      <p v-if="store.problems[created]" role="alert">{{ store.problems[created]!.text }}</p>
    </div>
    <BoardForm v-else ref="form" :machines="machines" @created="(id: string) => { created = id; }" />
    <template #footer>
      <template v-if="created">
        <Button severity="secondary" label="Close" @click="close(false)" />
        <Button severity="secondary" label="Review config.ini" data-testid="review-config" @click="review" />
        <Button label="Start now" :loading="store.busy[created]" data-testid="start-new-board" @click="void start()" />
      </template>
      <template v-else>
        <Button severity="secondary" label="Cancel" @click="close(false)" />
        <Button
          label="Create" :loading="form?.is_busy" :disabled="!form?.can_submit" data-testid="confirm-create-board"
          @click="void form?.submit()"
        />
      </template>
    </template>
  </Dialog>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Dialog from 'primevue/dialog';
import { ref, useTemplateRef } from 'vue';
import { useRouter } from 'vue-router';
import type { MachineSummary } from '@shared-types/generated';

// Ours
import BoardForm from './BoardForm.vue';
import { use_boards_store } from '../../stores/boards';

/** Creates a board, then offers to look at its config or to start it. */
defineProps<{ visible: boolean; machines: readonly MachineSummary[] }>();
const emit = defineEmits<{ 'update:visible': [visible: boolean] }>();
const store = use_boards_store();
const router = useRouter();
const form = useTemplateRef('form');
const created = ref<string | null>(null);

/** Closing forgets the board just made, so the next opening shows the form. */
function close(next: boolean): void {
    if (!next) created.value = null;
    emit('update:visible', next);
}

/** Opens the new board's config tab. */
function review(): void {
    const id = created.value;
    close(false);
    if (id) void router.push({ path: `/boards/${id}`, query: { tab: 'config' } });
}

/** Starts the new board; a refusal stays in the dialog. */
async function start(): Promise<void> {
    const id = created.value;
    if (!id) return;
    await store.act(id, 'start');
    if (!store.problems[id]) close(false);
}
</script>
