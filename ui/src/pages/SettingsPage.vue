<template>
  <main class="settings" data-testid="settings-page">
    <h2>Settings</h2>
    <PreferencesSection />
    <section class="settings__sound" aria-labelledby="sound-settings-title" data-testid="sound-settings">
      <h3 id="sound-settings-title">Sound</h3>
      <VolumeSettings />
    </section>
    <section v-if="settings !== null" aria-labelledby="emulation-settings-title" data-testid="emulation-settings">
      <h3 id="emulation-settings-title">Board emulation</h3>
      <label>
        Boards run
        <select
          :value="settings.boards.emulation" :disabled="saving || emulation_source === 'env'"
          data-testid="board-emulation" aria-describedby="board-emulation-description" @change="set_emulation"
        >
          <option value="exact">Exact: the real Smoothie firmware, step by step</option>
          <option value="fast">Fast: the bench runs the G-code, whole moves</option>
        </select>
      </label>
      <p id="board-emulation-description">
        Exact runs the real firmware and removes material step by step. Fast answers on the same ports with
        the same console, but plans and simulates whole moves, which is much cheaper for testing host software.
        Running boards restart in the new mode.
        <span v-if="emulation_source === 'env'">Set by the environment.</span>
      </p>
    </section>
    <section v-if="settings !== null" aria-labelledby="session-settings-title">
      <h3 id="session-settings-title">New live sessions</h3>
      <label>
        <input
          type="checkbox" :checked="settings.session.strict_compatibility"
          :disabled="saving || strict_source === 'env'" aria-describedby="strict-compatibility-description"
          @change="set_strict_compatibility"
        >
        Hold on a blocking compatibility finding
      </label>
      <p id="strict-compatibility-description">
        Simulated time waits when the board configuration conflicts with the machine definition.
        <span v-if="strict_source === 'env'">Set by the environment.</span>
      </p>
      <label>
        When a board restarts
        <select
          :value="settings.session.on_board_restart" :disabled="saving || restart_source === 'env'"
          data-testid="on-board-restart" @change="set_on_board_restart"
        >
          <option value="keep_workpiece">Keep the workpiece</option>
          <option value="reset_workpiece">Restore the initial stock</option>
          <option value="ask">Ask me</option>
        </select>
      </label>
      <p>
        Applies to live sessions started after the change.
        <span v-if="restart_source === 'env'">Set by the environment.</span>
      </p>
      <label>
        Default workpiece pitch (mm)
        <input
          type="number" min="0.01" max="1" step="0.01" :value="settings.workpiece.default_pitch_mm"
          :disabled="saving || pitch_source === 'env'" data-testid="default-pitch" @change="set_default_pitch"
        >
      </label>
      <p>Used by a new workpiece that gives no pitch.</p>
      <label>
        Resolution mode
        <select
          :value="settings.resolution.default_mode" :disabled="saving || resolution_overridden('default_mode')"
          data-testid="resolution-mode" @change="set_resolution_text('default_mode', $event)"
        >
          <option value="optimized">Optimized</option>
          <option value="full">Full resolution</option>
        </select>
      </label>
      <label>
        Display quality (pixels per ray spacing)
        <input
          type="number" min="0.25" max="16" step="0.25" :value="settings.resolution.target_pixels_per_cell"
          :disabled="saving || resolution_overridden('target_pixels_per_cell')" data-testid="resolution-quality"
          @change="set_resolution_number('target_pixels_per_cell', $event)"
        >
      </label>
      <label>
        Memory budget (MB, 0 for unlimited)
        <input
          type="number" min="0" step="64" :value="settings.resolution.memory_budget_mb"
          :disabled="saving || resolution_overridden('memory_budget_mb')" data-testid="resolution-budget"
          @change="set_resolution_number('memory_budget_mb', $event)"
        >
      </label>
      <label>
        Probe pitch (mm)
        <input
          type="number" min="0.001" max="1" step="0.001" :value="settings.resolution.probe_pitch_mm"
          :disabled="saving || resolution_overridden('probe_pitch_mm')" data-testid="resolution-probe-pitch"
          @change="set_resolution_number('probe_pitch_mm', $event)"
        >
      </label>
      <p>Applied to running sessions at once and to new ones.</p>
      <label v-for="field in pace_fields" :key="field.key">
        {{ field.label }}
        <input
          type="number" min="1" step="1" :value="settings.pace[field.key]"
          :disabled="saving || settings.sources[`pace.${field.key}`] === 'env'" :data-testid="`pace-${field.key}`"
          @change="set_pace_number(field.key, $event)"
        >
      </label>
      <label>
        <input
          type="checkbox" :checked="settings.pace.is_auto_resume" :disabled="saving || settings.sources['pace.is_auto_resume'] === 'env'"
          data-testid="pace-is_auto_resume" @change="set_pace_resume"
        >
        Resume automatically after a load hold
      </label>
      <p>Pace controls how far the firmware may run ahead of the simulation; applied to running sessions at once.</p>
      <label>
        <input
          type="checkbox" :checked="settings.recorder.auto_start"
          :disabled="saving || recorder_source === 'env'" aria-describedby="recording-description"
          @change="set_auto_record"
        >
        Always record
      </label>
      <p id="recording-description">
        Start recording automatically when a live session starts.
        <span v-if="recorder_source === 'env'">Set by the environment.</span>
      </p>
    </section>
    <p v-if="settings === null && error === null" role="status">Loading settings…</p>
    <p v-if="saving" role="status">Saving settings…</p>
    <p v-if="error !== null" role="alert">{{ error }}</p>
    <button v-if="error !== null" type="button" :disabled="saving" @click="load">Reload settings</button>
    <RouterLink to="/welcome">Run the first-run setup again</RouterLink>
  </main>
</template>

<script setup lang="ts">
// External
import { storeToRefs } from 'pinia';
import { computed, onMounted } from 'vue';
import { RouterLink } from 'vue-router';

// Ours
import PreferencesSection from '../components/shell/PreferencesSection.vue';
import VolumeSettings from '../components/workshop/VolumeSettings.vue';
import { use_server_settings_store } from '../stores/server_settings';

const store = use_server_settings_store();
const { value: settings, error, is_saving: saving } = storeToRefs(store);
const strict_source = computed(() => settings.value?.sources['session.strict_compatibility']);
const recorder_source = computed(() => settings.value?.sources['recorder.auto_start']);
const load = store.load;

const emulation_source = computed(() => settings.value?.sources['boards.emulation']);

/** Switch between exact and fast board emulation; the server restarts running boards in the new mode. */
function set_emulation(event: Event): void {
    if (!(event.target instanceof HTMLSelectElement) || settings.value === null || saving.value) return;
    const emulation = event.target.value;
    event.target.value = settings.value.boards.emulation;
    store.update({ boards: { emulation } });
}

const restart_source = computed(() => settings.value?.sources['session.on_board_restart']);

const pitch_source = computed(() => settings.value?.sources['workpiece.default_pitch_mm']);

type PaceKey = 'window_us' | 'probe_window_us' | 'lag_engage_us' | 'lag_release_us';
const pace_fields: { key: PaceKey; label: string }[] = [
    { key: 'window_us', label: 'Grant window (µs)' },
    { key: 'probe_window_us', label: 'Probe grant window (µs)' },
    { key: 'lag_engage_us', label: 'Simulation lag that starts throttling (µs)' },
    { key: 'lag_release_us', label: 'Simulation lag that ends throttling (µs)' },
];

/** Save a numeric pace setting; the server refuses combinations that do not fit and the form reverts. */
function set_pace_number(key: PaceKey, event: Event): void {
    if (!(event.target instanceof HTMLInputElement) || settings.value === null || saving.value) return;
    const value = Number(event.target.value);
    event.target.value = String(settings.value.pace[key]);
    if (Number.isInteger(value) && value > 0) store.update({ pace: { [key]: value } });
}

/** Save whether a load hold resumes by itself. */
function set_pace_resume(event: Event): void {
    if (!(event.target instanceof HTMLInputElement) || settings.value === null || saving.value) return;
    const is_auto_resume = event.target.checked;
    event.target.checked = settings.value.pace.is_auto_resume;
    store.update({ pace: { is_auto_resume } });
}

type ResolutionKey = 'default_mode' | 'target_pixels_per_cell' | 'memory_budget_mb' | 'probe_pitch_mm';

function resolution_overridden(key: ResolutionKey): boolean {
    return settings.value?.sources[`resolution.${key}`] === 'env';
}

/** Save a resolution default that is text. */
function set_resolution_text(key: ResolutionKey, event: Event): void {
    if (!(event.target instanceof HTMLSelectElement) || settings.value === null || saving.value) return;
    const value = event.target.value;
    event.target.value = String(settings.value.resolution[key]);
    store.update({ resolution: { [key]: value } });
}

/** Save a numeric resolution default. */
function set_resolution_number(key: ResolutionKey, event: Event): void {
    if (!(event.target instanceof HTMLInputElement) || settings.value === null || saving.value) return;
    const value = Number(event.target.value);
    event.target.value = String(settings.value.resolution[key]);
    if (Number.isFinite(value)) store.update({ resolution: { [key]: value } });
}

/** Save the pitch used by workpieces created without one. */
function set_default_pitch(event: Event): void {
    if (!(event.target instanceof HTMLInputElement) || settings.value === null || saving.value) return;
    const default_pitch_mm = Number(event.target.value);
    event.target.value = String(settings.value.workpiece.default_pitch_mm);
    if (Number.isFinite(default_pitch_mm)) store.update({ workpiece: { default_pitch_mm } });
}

/** Apply the board restart policy to sessions started after the change. */
function set_on_board_restart(event: Event): void {
    if (!(event.target instanceof HTMLSelectElement) || settings.value === null || saving.value) return;
    const on_board_restart = event.target.value;
    event.target.value = settings.value.session.on_board_restart;
    store.update({ session: { on_board_restart } });
}

/** Apply strict compatibility to sessions started after the change. */
function set_strict_compatibility(event: Event): void {
    if (!(event.target instanceof HTMLInputElement) || settings.value === null || saving.value) return;
    const input = event.target;
    const strict_compatibility = input.checked;
    input.checked = settings.value.session.strict_compatibility;
    store.update({ session: { strict_compatibility } });
}

/** Apply automatic recording to sessions started after the change. */
function set_auto_record(event: Event): void {
    if (!(event.target instanceof HTMLInputElement) || settings.value === null || saving.value) return;
    const input = event.target;
    const auto_start = input.checked;
    input.checked = settings.value.recorder.auto_start;
    store.update({ recorder: { auto_start } });
}

onMounted(load);
</script>

<style scoped>
.settings { display: grid; gap: 0.75rem; justify-items: start; }
.settings__sound { width: min(30rem, 100%); }
.settings h2, .settings h3 { margin: 0 0 0.5rem; }
.settings label { display: flex; align-items: center; gap: 0.5rem; }
.settings p { margin: 0.25rem 0 0.75rem; color: var(--p-text-muted-color); }
.settings a { color: var(--p-primary-color); }
</style>
