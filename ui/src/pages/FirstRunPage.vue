<template>
  <main class="first-run" data-testid="first-run-page">
    <h2>Set up the bench</h2>
    <p v-if="error" role="alert">{{ error }} <Button size="small" text label="Retry" @click="void refresh()" /></p>
    <Stepper v-if="status" v-model:value="shown">
      <StepList>
        <Step v-for="(item, index) in STEPS" :key="item.id" :value="index + 1" :disabled="index > 0 && !done.firmware">
          {{ item.label }}{{ done[item.id] ? ' (done)' : '' }}
        </Step>
      </StepList>
      <StepPanels>
        <StepPanel :value="1">
          <ErrorBoundary label="Firmware step"><FirmwareStep @check="void refresh()" /></ErrorBoundary>
          <Button label="Continue" :disabled="!done.firmware" data-testid="first-next-firmware" @click="step = 'machine'" />
        </StepPanel>
        <StepPanel :value="2">
          <ErrorBoundary label="Machine step"><MachineStep @created="on_machine" /></ErrorBoundary>
          <Button label="Continue" :disabled="!done.machine" data-testid="first-next-machine" @click="step = 'board'" />
        </StepPanel>
        <StepPanel :value="3">
          <ErrorBoundary label="Board step"><BoardStep :board="board" :machine_id="machine_id" @created="on_board" /></ErrorBoundary>
          <Button label="Continue" :disabled="!done.board" data-testid="first-next-board" @click="step = 'start'" />
        </StepPanel>
        <StepPanel :value="4">
          <ErrorBoundary label="Start step"><StartStep :board="board" /></ErrorBoundary>
        </StepPanel>
      </StepPanels>
    </Stepper>
  </main>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Step from 'primevue/step';
import StepList from 'primevue/steplist';
import StepPanel from 'primevue/steppanel';
import StepPanels from 'primevue/steppanels';
import Stepper from 'primevue/stepper';
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import type { SetupStatus } from '@shared-types/generated';

// Ours
import ErrorBoundary from '../components/ErrorBoundary.vue';
import BoardStep from '../components/first_run/BoardStep.vue';
import FirmwareStep from '../components/first_run/FirmwareStep.vue';
import MachineStep from '../components/first_run/MachineStep.vue';
import StartStep from '../components/first_run/StartStep.vue';
import { done_steps, first_open_step } from '../format/first_run';
import type { FirstRunStep } from '../format/first_run';
import { use_services } from '../services';
import { use_boards_store } from '../stores/boards';
import { use_definition_library_store } from '../stores/definition_library';

/** Firmware, a machine, a board, then start it; each step is already done when the server says so. */
const STEPS = [
    { id: 'firmware', label: 'Firmware' }, { id: 'machine', label: 'Machine' }, { id: 'board', label: 'Board' }, { id: 'start', label: 'Start' },
] as const;
const services = use_services();
const boards = use_boards_store();
const library = use_definition_library_store();
const status = shallowRef<SetupStatus | null>(null);
const error = ref<string | null>(null);
const step = ref<FirstRunStep>('firmware');
const machine_id = ref<string | null>(null);
/** The stepper numbers its steps from 1 and prints the number in each circle. */
const shown = computed({
    get: () => STEPS.findIndex(item => item.id === step.value) + 1,
    set: (value: number) => { step.value = STEPS[value - 1]?.id ?? step.value; },
});
const board_id = ref<string | null>(null);
const done = computed(() => (status.value ? done_steps(status.value) : { firmware: false, machine: false, board: false, start: false }));
const board = computed(() => boards.boards.find(item => item.definition.board_id === board_id.value) ?? boards.boards[0] ?? null);
let unfollow: (() => void) | null = null;

/** Reads the status, the boards and the machines again. */
async function refresh(): Promise<void> {
    const [answer] = await Promise.all([services.system.setup_status(), boards.load(), library.refresh()]);
    if (answer.is_ok) status.value = answer.value;
    error.value = answer.is_ok ? null : answer.error.message;
}

/** A machine was made: the board step offers it. */
function on_machine(id: string): void {
    machine_id.value = id;
    void refresh();
}

/** A board was made: the following steps use it. */
function on_board(id: string): void {
    board_id.value = id;
    void refresh();
}

/* The board list can show a new board, and unmount the form, before the form's `created` event is sent. */
watch(() => board.value?.definition.board_id, () => void refresh());

/** Coming back from the builder tab shows what was made there. */
function on_focus(): void {
    void refresh();
}

onMounted(async () => {
    unfollow = boards.follow();
    window.addEventListener('focus', on_focus);
    await refresh();
    if (status.value) step.value = first_open_step(status.value);
});
onBeforeUnmount(() => {
    unfollow?.();
    window.removeEventListener('focus', on_focus);
});
</script>

<style scoped>
.first-run { max-width: 60rem; }
/* Narrow screens: the step headers wrap instead of being clipped. */
.first-run :deep(.p-steplist) { flex-wrap: wrap; }
</style>
