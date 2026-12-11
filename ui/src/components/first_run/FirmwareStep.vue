<template>
  <div data-testid="firmware-step">
    <p v-if="!store.firmware">Reading the firmware status...</p>
    <template v-else>
      <p>Firmware: <strong>{{ store.firmware.state }}</strong> (<code>{{ store.firmware.executable_display }}</code>)</p>
      <p v-if="store.firmware.how_to_fix">
        {{ store.firmware.how_to_fix }}
        <Button size="small" text label="Copy" @click="copy(store.firmware.how_to_fix)" />
      </p>
    </template>
    <Button severity="secondary" label="Check again" data-testid="check-firmware" @click="emit('check')" />
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';

// Ours
import { use_boards_store } from '../../stores/boards';

/** Whether the board firmware can be started, and what to do when it cannot. */
const emit = defineEmits<{ check: [] }>();
const store = use_boards_store();

/** Copies a text; a browser without a clipboard leaves it selectable on the page. */
function copy(text: string): void {
    void navigator.clipboard?.writeText(text).catch(() => undefined);
}
</script>
