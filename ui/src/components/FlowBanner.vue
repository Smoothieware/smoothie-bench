<template>
  <div v-if="visible || compatibility_blocked || findings.length" class="flow-banners">
    <div
      v-if="compatibility_blocked || findings.length"
      class="flow-banner"
      role="status"
      :data-testid="compatibility_is_primary ? 'flow-banner' : 'compatibility-banner'"
    >
      <IconHandStop v-if="compatibility_blocked" :size="18" class="flow-banner__icon" aria-hidden="true" />
      <IconAlertTriangle v-else :size="18" class="flow-banner__icon" aria-hidden="true" />
      <div class="flow-banner__body">
        <strong>The board config does not match the machine definition</strong>
        <span v-if="compatibility_blocked">Fix the blocking findings and restart the board to continue.</span>
        <ul v-if="findings.length" class="flow-banner__findings">
          <li v-for="finding in findings" :key="finding.subject ?? finding.message">
            <span class="flow-banner__finding">{{ finding.message }}</span>
            <RouterLink
              v-if="finding.subject"
              :to="{ name: 'board_detail', params: { board_id: finding.subject }, query: { tab: 'config' } }"
            >Open {{ finding.subject }} config.ini</RouterLink>
          </li>
        </ul>
      </div>
      <RouterLink :to="{ path: '/configuration/compatibility', query: { machine: machine_id } }">
        Open machine compatibility
      </RouterLink>
    </div>
    <div
      v-if="visible && !compatibility_is_primary"
      class="flow-banner"
      role="status"
      aria-live="polite"
      data-testid="flow-banner"
    >
      <IconHandStop :size="18" class="flow-banner__icon" />
      <div class="flow-banner__body">
        <strong data-testid="flow-banner-title">{{ title }}</strong>
        <span data-testid="flow-banner-cause">{{ cause_text }}</span>
        <span v-if="numbers !== ''" class="flow-banner__numbers" data-testid="flow-banner-numbers">{{ numbers }}</span>
        <span v-if="flow.held_entries_last_minute > 10" class="flow-banner__repeat" data-testid="flow-banner-repeated">
          Held {{ flow.held_entries_last_minute }} times in the last minute; consider a coarser pitch or Optimized mode.
        </span>
      </div>
      <div class="flow-banner__actions">
        <Button
          v-for="code in actions"
          :key="code"
          size="small"
          :severity="code === 'resume_now' ? 'warn' : 'secondary'"
          :data-testid="`flow-action-${code}`"
          @click="emit('action', code)"
        >
          {{ suggestion_text(code) }}
        </Button>
        <label class="flow-banner__toggle">
          <Checkbox
            :model-value="flow.resume_automatically"
            binary
            input-id="flow-resume-automatically"
            data-testid="flow-resume-automatically"
            @update:model-value="(value: boolean) => emit('resume_automatically', value)"
          />
          <span>Resume automatically</span>
        </label>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconHandStop } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Checkbox from 'primevue/checkbox';
import { computed } from 'vue';
import { RouterLink } from 'vue-router';

// Ours
import type { FlowStatus, Warning } from '@shared-types/generated';
import { FLOW_CAUSE_TEXT, SUGGESTION_TEXT } from '../stores/resolution';

/** Inputs. */
interface Props {
    /** The session's flow state. */
    flow: FlowStatus;
    machine_id?: string;
    warnings?: readonly Warning[];
}

const props = defineProps<Props>();
const emit = defineEmits<{ action: [code: string]; resume_automatically: [on: boolean] }>();

/** Shown while Held, and before the first grant. */
const visible = computed(() => props.flow.flow.state === 'held');
const recovering = computed(() => props.flow.flow.primary === 'simulator_recovering');
const compatibility_is_primary = computed(() => props.flow.flow.primary === 'compatibility_blocked');
const compatibility_blocked = computed(() => compatibility_is_primary.value
    || props.flow.flow.others.includes('compatibility_blocked'));
const findings = computed(() => (props.warnings ?? []).filter(warning => warning.code === 'session.config_incompatible'));
const title = computed(() => {
    if (!props.flow.first_grant_sent) {
        return 'Waiting for first grant';
    }
    return recovering.value ? 'Simulator restarting' : 'Simulation held';
});
const cause_text = computed(() => {
    const primary = props.flow.flow.primary;
    return primary === null ? 'The board is waiting for the bench.' : FLOW_CAUSE_TEXT[primary];
});
const numbers = computed(() => {
    if (recovering.value) {
        return '';
    }
    const f = props.flow;
    const parts = [`backlog ${f.backlog_ms.toFixed(0)} ms`, `grant window ${(f.flow.window_us / 1000).toFixed(0)} ms`];
    if (f.dropped_records > 0) {
        parts.push(`${f.dropped_records} records dropped by the firmware`);
    }
    return parts.join(' · ');
});
/** No actions while the simulator restarts (spec 12 section 12.11). */
const actions = computed(() => (recovering.value ? [] : props.flow.suggestions));

/** Button text of a suggestion code. */
function suggestion_text(code: string): string {
    return SUGGESTION_TEXT[code] ?? code;
}
</script>

<style scoped>
.flow-banners { display: contents; }
.flow-banner { display: flex; flex-wrap: wrap; gap: 0.5rem 1rem; align-items: center; padding: 0.5rem 0.75rem; background: #3a3012; color: #f6e7b0; border-bottom: 1px solid #5a4a1a; font-size: 0.875rem; }
.flow-banner__icon { flex: none; }
.flow-banner__body { display: flex; flex-direction: column; gap: 0.15rem; flex: 1 1 16rem; min-width: 0; }
.flow-banner__numbers, .flow-banner__repeat { opacity: 0.85; font-size: 0.8rem; }
.flow-banner__actions { display: flex; flex-wrap: wrap; gap: 0.4rem; align-items: center; }
.flow-banner__findings { margin: 0.25rem 0; padding-inline-start: 1.25rem; }
.flow-banner__finding { display: block; white-space: pre-line; }
.flow-banner a { color: inherit; text-decoration: underline; }
.flow-banner__toggle { display: inline-flex; gap: 0.35rem; align-items: center; cursor: pointer; }
</style>
