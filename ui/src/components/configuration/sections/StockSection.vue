<template>
  <section class="stock-section">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <p>The stock belongs to a running session, not to the machine definition. This browser remembers the last one per machine.</p>
    <Message v-if="session.session === null" severity="info" :closable="false">No session is running: start the server with a simulated machine to create stock. The memory estimate works without one.</Message>
    <div v-if="workpiece.summary !== null" class="stock-section__current" data-testid="stock-current">
      <span>In the session: {{ workpiece.summary.name }}, {{ workpiece.summary.full_pitch_mm }} mm pitch, {{ format_volume(workpiece.summary.removed_mm3) }} removed.</span>
      <Button size="small" severity="danger" outlined :disabled="workpiece.is_busy" data-testid="stock-reset" @click="ask_reset">
        <IconRestore :size="16" /> Reset workpiece
      </Button>
    </div>
    <StockForm
      :key="machine_id" :initial="remembered" hide_cancel :estimate="workpiece.estimate" :is_estimating="workpiece.is_estimating"
      :is_busy="workpiece.is_busy || session.session === null" :problem="workpiece.last_problem"
      @draft="estimate" @submit="create"
    />
    <Dialog v-model:visible="is_confirming" modal header="Reset workpiece" :style="{ width: 'min(26rem, 95vw)' }">
      <p>All material removed or added is lost and the initial stock comes back.</p>
      <template #footer>
        <Button severity="secondary" text @click="is_confirming = false">Cancel</Button>
        <Button severity="danger" data-testid="stock-reset-confirm" @click="reset">Reset</Button>
      </template>
    </Dialog>
  </section>
</template>

<script setup lang="ts">
// External
import { IconRestore } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Dialog from 'primevue/dialog';
import Message from 'primevue/message';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import type { Component } from 'vue';

// Ours
import type { WorkpieceCreate } from '@shared-types/generated';
import { format_volume } from '../../../format/stock_form';
import { use_services } from '../../../services';
import { read_preference, write_preference } from '../../../services/local_preferences';
import { use_session_store } from '../../../stores/session';
import { use_workpiece_store } from '../../../stores/workpiece';
import StockForm from '../../StockForm.vue';
import { is_delete_confirmed } from '../confirm_delete';

/** The stock of the running session: shape, material, pitch with its memory estimate, create and reset. */
defineProps<{ label: string; icon: Component; section_id: string }>();

const services = use_services();
const session = use_session_store();
const workpiece = use_workpiece_store();
const is_confirming = ref(false);

const machine_id = computed(() => session.session?.machine_id ?? 'none');
const remembered = computed(() => read_preference(`stock_draft.${machine_id.value}`, is_create) ?? read_preference(`stock.${machine_id.value}`, is_create));

/** Whether a stored value looks like a create request. */
function is_create(value: unknown): value is WorkpieceCreate {
    return typeof value === 'object' && value !== null && 'shape' in value && 'pitch_mm' in value && 'origin_in_machine_mm' in value;
}

/** Remembers a settled draft and asks what it would cost. */
function estimate(draft: WorkpieceCreate, mesh: File | null): void {
    write_preference(`stock_draft.${machine_id.value}`, draft);
    workpiece.edited_stock = draft;
    void workpiece.request_estimate(draft, services, mesh);
}

/** Creates the stock in the session. */
function create(body: WorkpieceCreate, mesh: File | null): void {
    write_preference(`stock.${machine_id.value}`, body);
    void workpiece.create(body, mesh);
}

/** Resets, asking first unless this viewer switched confirmations off. */
function ask_reset(): void {
    if (is_delete_confirmed()) is_confirming.value = true;
    else reset();
}

/** Restores the initial stock. */
function reset(): void {
    is_confirming.value = false;
    void workpiece.reset();
}

onMounted(() => {
    void session.start(services).catch((error: unknown) => {
        console.error('Error in StockSection.vue:onMounted, session start failed', error);
    });
});

onBeforeUnmount(() => {
    workpiece.edited_stock = null;
    session.stop();
    // `stop` closes the socket the builder's board checks listen on.
    services.ws.connect();
});
</script>

<style scoped>
.stock-section { display: grid; gap: 0.75rem; max-width: 34rem; }
.stock-section h2 { display: flex; align-items: center; gap: 0.5rem; margin: 0; }
.stock-section__current { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.5rem; }
</style>
