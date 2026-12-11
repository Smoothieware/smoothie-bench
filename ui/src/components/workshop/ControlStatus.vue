<template>
  <dl class="status" data-testid="control-status">
    <template v-if="report.work_mm !== null"><dt>Work position</dt><dd data-testid="status-work">{{ axes(report.work_mm) }} mm</dd></template>
    <template v-if="report.requested_feed !== null">
      <dt>Feed</dt>
      <dd data-testid="status-feed">{{ report.current_feed === null ? '' : `${Math.round(report.current_feed)} now, ` }}{{ Math.round(report.requested_feed) }} mm/min programmed<template v-if="report.override_percent !== null">, override {{ Math.round(report.override_percent) }} %</template></dd>
    </template>
    <template v-if="report.s_value !== null"><dt>Spindle or laser S</dt><dd data-testid="status-s">{{ report.s_value }}</dd></template>
    <template v-if="report.laser_power !== null"><dt>Laser power now</dt><dd>{{ report.laser_power }}</dd></template>
    <template v-for="heat in report.temperatures" :key="heat.name">
      <dt>Temperature {{ heat.name }}</dt><dd>{{ heat.current_c.toFixed(1) }} °C, target {{ heat.target_c.toFixed(0) }} °C</dd>
    </template>
    <template v-if="report.job !== null">
      <dt>Job</dt>
      <dd data-testid="status-job"><progress :value="report.job.percent" max="100" aria-label="Job progress" /> {{ report.job.percent }} %, {{ report.job.elapsed_s }} s</dd>
    </template>
  </dl>
  <p v-if="report.state === 'Alarm'" role="alert" class="status__alarm">Alarm: the machine halted (an abort, a limit switch or a refused move). Check the console, clear the cause, then press Unlock.</p>
</template>

<script setup lang="ts">
// Ours
import type { StatusReport } from '../../workshop/status_report';

/** What the board's last status reply said. */
defineProps<{ report: StatusReport }>();

/** Names the first three axes of a position. */
function axes(position: number[]): string {
    return position.slice(0, 3).map((value, index) => `${'XYZ'[index]} ${value.toFixed(3)}`).join('  ');
}
</script>

<style scoped>
.status { display: grid; grid-template-columns: auto 1fr; gap: 0.15rem 0.75rem; margin: 0; font-size: 0.85rem; }
.status dt { opacity: 0.7; }
.status dd { margin: 0; font-family: monospace; }
.status__alarm { margin: 0; color: #ff8a80; }
</style>
