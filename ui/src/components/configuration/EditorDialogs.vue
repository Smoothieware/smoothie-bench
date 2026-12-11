<template>
  <div class="editor-dialogs">
    <Dialog :visible="editor.pending_draft !== null && editor.editor_state !== 'locked_elsewhere'" modal :closable="false" header="Recover unsaved changes" :style="{ width: '30rem' }">
      <p>This browser holds unsaved changes of this machine from {{ draft_time }}.</p>
      <div class="editor-dialogs__actions">
        <Button severity="secondary" label="Discard them" data-testid="drop-draft" @click="void editor.drop_draft()" />
        <Button label="Recover" data-testid="recover-draft" @click="editor.recover_draft()" />
      </div>
    </Dialog>
    <Dialog :visible="editor.editor_state === 'conflict'" modal :closable="false" header="Saved elsewhere" :style="{ width: '32rem' }">
      <p>This machine was saved elsewhere after you opened it. Parts of your copy that differ from the server's:</p>
      <ul><li v-for="member in differences" :key="member">{{ words(member) }}</li></ul>
      <p v-if="editor.server_copy === null">The server's version could not be read; discard and reload.</p>
      <div class="editor-dialogs__actions">
        <Button v-if="editor.server_copy === null" label="Discard and reload" @click="void editor.discard_changes()" />
        <template v-else>
          <Button severity="secondary" label="Take the server's version" data-testid="take-server" @click="void editor.resolve_conflict('take_server')" />
          <Button v-if="editor.is_dirty" severity="danger" label="Overwrite with mine" data-testid="keep-mine" @click="void editor.resolve_conflict('keep_mine')" />
        </template>
      </div>
    </Dialog>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Dialog from 'primevue/dialog';
import { computed } from 'vue';

// Ours
import { local_time, words } from '../../format/words';
import { use_definition_editor_store } from '../../stores/definition_editor';
import { read_pointer } from '../../stores/definition_patch';

const editor = use_definition_editor_store();
const draft_time = computed(() => local_time(new Date(editor.pending_draft?.saved_at_ms ?? 0).toISOString()));
/** Top-level members where this copy and the server's differ. */
const differences = computed(() => {
    const mine = editor.definition;
    const theirs = editor.server_copy?.definition;
    if (mine === null || theirs === undefined) return [];
    return Object.keys(mine).filter(key => JSON.stringify(read_pointer(mine, `/${key}`).value)
        !== JSON.stringify(read_pointer(theirs, `/${key}`).value));
});
</script>

<style scoped>
.editor-dialogs__actions { display: flex; justify-content: flex-end; gap: 0.5rem; }
</style>
