<template>
  <section class="wizard-compatibility" aria-labelledby="wizard-findings-heading" data-testid="wizard-compatibility">
    <h3 id="wizard-findings-heading">Wizard findings</h3>
    <p>These findings use the saved wizard answers.</p>
    <p v-if="is_loading" role="status">Loading wizard findings…</p>
    <div v-else-if="is_stale" role="status">
      <p>The machine was saved elsewhere. Reload it to see the current wizard findings.</p>
      <Button label="Reload saved machine" size="small" text :disabled="!can_reload" @click="void reload_machine()" />
    </div>
    <div v-else-if="issue">
      <p role="alert">{{ issue }}</p>
      <Button label="Retry wizard findings" size="small" text @click="retry()" />
    </div>
    <template v-else-if="advice">
      <p v-if="advice.findings.length === 0 && advice.inactive_acknowledgements.length === 0">The wizard reported no findings.</p>
      <p v-if="editor.is_dirty" role="status">Save or discard your machine edits before changing acknowledgements.</p>
      <ul class="wizard-compatibility__findings">
        <li v-for="finding in advice.findings" :key="finding.finding_id" :data-finding-id="finding.finding_id"
            :class="{ 'wizard-compatibility__finding--forced': finding.acknowledged }">
          <div class="wizard-compatibility__status">
            <code>{{ finding.code }}</code>
            <Tag :value="finding.severity" :severity="finding.severity === 'error' ? 'danger' : 'secondary'" />
            <Tag v-if="finding.acknowledged" value="Forced" severity="secondary" />
          </div>
          <p>{{ finding.message }}</p>
          <ul v-if="finding.evidence.length"><li v-for="item in finding.evidence" :key="item">{{ item }}</li></ul>
          <p v-if="finding.acknowledgement_expired" class="wizard-compatibility__expired">{{ finding.acknowledgement_expiry_reason }}</p>
          <div v-if="finding.acknowledgeable" class="wizard-compatibility__status">
            <Button v-if="!finding.acknowledged && finding.subject_hash !== null" label="Force" size="small" text
                :aria-label="`Force ${finding.finding_id}`" :disabled="!can_reload"
                @click="void force(finding)" />
            <Button v-if="finding.acknowledged || finding.acknowledgement_expired" label="Un-force" size="small" text
                :aria-label="`Un-force ${finding.finding_id}`" :disabled="!can_reload"
                @click="void editor.update_wizard_acknowledgement({ action: 'unforce', finding_id: finding.finding_id })" />
          </div>
        </li>
        <li v-for="ack in advice.inactive_acknowledgements" :key="`inactive-${ack.finding_id}`" :data-finding-id="ack.finding_id">
          <code>{{ ack.finding_id }}</code>
          <p class="wizard-compatibility__expired">Acknowledgement inactive. This record has no matching finding in the current wizard check.</p>
          <Button label="Un-force" size="small" text :aria-label="`Un-force ${ack.finding_id}`" :disabled="!can_reload"
              @click="void editor.update_wizard_acknowledgement({ action: 'unforce', finding_id: ack.finding_id })" />
        </li>
      </ul>
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Tag from 'primevue/tag';

// Ours
import type { DesignFinding } from '@shared-types/generated';
import { use_saved_design_advice } from '../../../composables/use_saved_design_advice';
import { use_definition_editor_store } from '../../../stores/definition_editor';

const editor = use_definition_editor_store();
const { advice, is_stale, is_loading, issue, can_reload, retry, reload_machine } = use_saved_design_advice();

/** Names the reviewed inputs when forcing a finding. */
async function force(finding: DesignFinding): Promise<void> {
    if (finding.subject_hash === null) return;
    await editor.update_wizard_acknowledgement({
        action: 'force', finding_id: finding.finding_id, subject_hash: finding.subject_hash,
    });
}
</script>

<style scoped>
.wizard-compatibility { margin-top: 1.25rem; }
.wizard-compatibility__findings { list-style: none; padding: 0; }
.wizard-compatibility__findings > li { padding: 0.75rem 0.25rem; border-top: 1px solid var(--p-content-border-color); }
.wizard-compatibility__finding--forced { color: var(--p-text-muted-color); }
.wizard-compatibility__status { display: flex; align-items: center; flex-wrap: wrap; gap: 0.45rem; }
.wizard-compatibility__expired { color: var(--p-text-muted-color); }
</style>
