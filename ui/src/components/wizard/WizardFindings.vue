<template>
  <section v-if="findings.length || definition_findings.length" class="wizard-findings" aria-labelledby="guided-findings">
    <h2 id="guided-findings">Design findings</h2>
    <ul>
      <li v-for="finding in findings" :key="finding.finding_id" :class="{ 'wizard-findings__forced': finding.acknowledged }">
        <span>{{ finding.severity === 'error' ? 'Blocking' : finding.acknowledged ? 'Forced' : 'Advice' }}</span>
        <p>{{ finding.message }}</p>
        <p v-for="line in finding.evidence" :key="line" class="wizard-findings__evidence">{{ line }}</p>
        <small v-if="finding.acknowledgement_expired">{{ finding.acknowledgement_expiry_reason }}</small>
        <div class="wizard-findings__actions">
          <RouterLink v-if="steps.some(step => step === finding.step)" :to="`${base_route}/${finding.step}`">Open step</RouterLink>
          <Button v-if="finding.acknowledgeable" size="small" text :disabled="disabled"
            :label="finding.acknowledged ? 'Un-force' : 'Force'" @click="emit('toggle', finding)" />
        </div>
      </li>
      <li v-for="finding in definition_findings" :key="`${finding.code}:${finding.path}`">
        <span>{{ finding.severity === 'error' ? 'Blocking' : 'Definition advice' }}</span>
        <p>{{ finding.message }}</p>
        <small>{{ finding.path }}</small>
      </li>
    </ul>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';

// Ours
import type { DefinitionFinding, DesignFinding } from '@shared-types/generated';

defineProps<{
    findings: DesignFinding[]; definition_findings: DefinitionFinding[];
    base_route: string; steps: string[]; disabled: boolean;
}>();
const emit = defineEmits<{ toggle: [finding: DesignFinding] }>();
</script>

<style scoped>
.wizard-findings h2 { font-size: 1rem; margin: .25rem 0 .6rem; }
.wizard-findings ul { display: grid; gap: .55rem; list-style: none; padding: 0; margin: 0; }
.wizard-findings li { border: 1px solid var(--p-content-border-color); border-left: 3px solid var(--p-orange-400); border-radius: .4rem; padding: .55rem .65rem; }
.wizard-findings li > span { font-size: .76rem; font-weight: 650; color: var(--p-text-muted-color); }
.wizard-findings li p { margin: .2rem 0; }
.wizard-findings li p.wizard-findings__evidence { font-size: .85rem; color: var(--p-text-muted-color); }
.wizard-findings__actions { display: flex; align-items: center; justify-content: space-between; font-size: .86rem; }
.wizard-findings__forced { opacity: .8; }
</style>
