<template>
  <Dialog
    :visible="visible"
    modal
    header="Stock"
    :style="{ width: '30rem' }"
    data-testid="stock-dialog"
    @update:visible="value => emit('update:visible', value)"
  >
    <StockForm
      :initial="initial"
      :estimate="estimate"
      :is_estimating="is_estimating"
      :is_busy="is_busy"
      :problem="problem"
      @cancel="emit('update:visible', false)"
      @draft="(create, mesh) => emit('draft', create, mesh)"
      @submit="(create, mesh) => emit('submit', create, mesh)"
    />
  </Dialog>
</template>

<script setup lang="ts">
// External
import Dialog from 'primevue/dialog';

// Ours
import type { WorkpieceCreate } from '@shared-types/generated';
import type { WorkpieceEstimate } from '../services/WorkpieceService';
import type { WorkpieceProblem } from '../stores/workpiece';
import StockForm from './StockForm.vue';

/** Inputs. */
interface Props {
    /** Whether the dialog is open. */
    visible: boolean;
    /** Latest estimate from the server. */
    estimate: WorkpieceEstimate | null;
    /** An estimate request is running. */
    is_estimating: boolean;
    /** A create command is running. */
    is_busy: boolean;
    /** Last server problem. */
    problem: WorkpieceProblem | null;
    /** Prefilled answers, such as the wizard's first workpiece. */
    initial?: WorkpieceCreate | null;
}

defineProps<Props>();

const emit = defineEmits<{
    'update:visible': [value: boolean];
    /** The validated request to create. */
    submit: [create: WorkpieceCreate, mesh: File | null];
    /** A valid draft settled (debounced); the parent asks for an estimate. */
    draft: [create: WorkpieceCreate, mesh: File | null];
}>();
</script>
