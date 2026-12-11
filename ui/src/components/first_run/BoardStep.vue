<template>
  <div data-testid="board-step">
    <template v-if="board">
      <p>{{ board.definition.board_id }} is ready. Connect to it, once started, at:</p>
      <ul>
        <li v-for="item in board.urls" :key="item.name"><code>{{ item.url }}</code></li>
      </ul>
      <p>Only the ports are redirected from this computer to the simulated board; no network interface is created.</p>
      <template v-if="config">
        <p v-if="findings?.every(item => item.severity === 'info')" data-testid="config-clean">config.ini matches the machine.</p>
        <ul v-if="findings?.length">
          <li v-for="item in findings" :key="item.finding_id">{{ item.severity }} {{ item.code }}: {{ item.title }}</li>
        </ul>
        <pre class="config" tabindex="0" aria-label="config.ini, read only">{{ config }}</pre>
      </template>
      <p v-if="error" role="alert">{{ error }}</p>
    </template>
    <template v-else>
      <BoardForm ref="form" :machines="library.summaries" :preselected="machine_id" @created="id => emit('created', id)" />
      <Button label="Create the board" :loading="form?.is_busy" :disabled="!form?.can_submit" data-testid="first-create-board" @click="void form?.submit()" />
    </template>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, ref, useTemplateRef, watch } from 'vue';
import type { BoardView, Finding } from '@shared-types/generated';

// Ours
import BoardForm from '../boards/BoardForm.vue';
import { use_services } from '../../services';
import { use_definition_library_store } from '../../stores/definition_library';

/** The first board: its form, then what was written to its card. */
const props = defineProps<{ board: BoardView | null; machine_id: string | null }>();
const emit = defineEmits<{ created: [board_id: string] }>();
const services = use_services();
const library = use_definition_library_store();
const form = useTemplateRef('form');
const config = ref('');
/** Null until the check answered: no finding list is not a clean one. */
const findings = ref<readonly Finding[] | null>(null);
const error = ref<string | null>(null);
const board_id = computed(() => props.board?.definition.board_id ?? null);

// Side effect only: read the card file and its check for the board shown.
watch(board_id, async id => {
    config.value = '';
    findings.value = null;
    error.value = null;
    if (id === null) return;
    const [file, report] = await Promise.all([services.board_config.file(id, 'config'), services.board_config.report(id)]);
    if (id !== board_id.value) return;
    if (file.is_ok) config.value = file.value.text;
    if (report.is_ok) findings.value = report.value.findings;
    error.value = !file.is_ok ? file.error.message : report.is_ok ? null : report.error.message;
}, { immediate: true });
</script>

<style scoped>
.config { max-height: 18rem; overflow: auto; border: 1px solid var(--p-content-border-color); border-radius: 6px; padding: 0.5rem; }
</style>
