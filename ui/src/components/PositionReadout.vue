<template>
  <section class="readout" aria-label="Positions" data-testid="position-readout">
    <h2><IconRuler :size="16" /> Positions</h2>
    <p v-if="rows.length === 0" class="readout__empty">No machine state yet</p>
    <table v-else>
      <thead>
        <tr><th>Axis</th><th>Bench</th><th>Firmware</th><th>Homed</th></tr>
      </thead>
      <tbody>
        <tr v-for="row in rows" :key="row.axis_id" :data-testid="`axis-${row.axis_id}`">
          <td class="readout__axis">{{ row.axis_id.toUpperCase() }}</td>
          <td class="readout__number">{{ format_mm(row.position) }}</td>
          <td class="readout__number">{{ format_mm(row.firmware_position) }}</td>
          <td>
            <span :class="['readout__homed', { 'readout__homed--yes': row.is_homed }]">
              <IconHome :size="14" /> {{ row.is_homed ? 'yes' : 'no' }}
            </span>
          </td>
        </tr>
      </tbody>
    </table>
    <dl class="readout__tool">
      <dt><IconTool :size="14" /> Tool tip</dt>
      <dd data-testid="tool-position">{{ tool_text }}</dd>
      <dt>Active tool</dt>
      <dd>{{ active_tool ?? '—' }}</dd>
      <dt>Pose</dt>
      <dd :class="{ 'readout__bad': !is_pose_valid }">{{ is_pose_valid ? 'valid' : 'rejected by the kinematics solver' }}</dd>
    </dl>
  </section>
</template>

<script setup lang="ts">
// External
import { IconHome, IconRuler, IconTool } from '@tabler/icons-vue';

// Ours
import { format_mm } from '../format/format';
import type { AxisRow } from '../stores/machine';

/** Inputs. */
interface Props {
    /** One row per axis. */
    rows: AxisRow[];
    /** Formatted tool tip position. */
    tool_text: string;
    /** Active tool id. */
    active_tool: string | null;
    /** Whether the solver accepted the last actuator values. */
    is_pose_valid: boolean;
}

defineProps<Props>();
</script>

<style scoped>
.readout h2 { display: flex; align-items: center; gap: 0.35rem; margin: 0 0 0.5rem; font-size: 0.95rem; }
.readout table { width: 100%; border-collapse: collapse; font-size: 0.85rem; }
.readout th { text-align: left; color: #9aa3ad; font-weight: 500; padding: 0.15rem 0.4rem; }
.readout td { padding: 0.15rem 0.4rem; border-top: 1px solid #262a30; }
.readout__axis { font-weight: 600; }
.readout__number { font-family: ui-monospace, monospace; text-align: right; }
.readout__homed { display: inline-flex; align-items: center; gap: 0.2rem; color: #9aa3ad; }
.readout__homed--yes { color: #7ddc8b; }
.readout__tool { display: grid; grid-template-columns: auto 1fr; gap: 0.2rem 0.75rem; margin: 0.75rem 0 0; font-size: 0.85rem; }
.readout__tool dt { display: flex; align-items: center; gap: 0.25rem; color: #9aa3ad; }
.readout__tool dd { margin: 0; font-family: ui-monospace, monospace; }
.readout__empty { color: #9aa3ad; font-size: 0.85rem; }
.readout__bad { color: #ffb4a8; }
</style>
