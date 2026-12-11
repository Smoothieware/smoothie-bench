<template>
  <div>
    <Dialog :visible="store.proposal !== null" modal :header="header" :style="{ width: '46rem', maxWidth: '95vw' }" @update:visible="close">
      <template v-if="store.proposal">
        <p>{{ store.proposal.finding.message }}</p>
        <p v-if="store.message" role="alert">{{ store.message }}</p>
        <Tabs v-if="store.proposal.preview.config_proposal" v-model:value="tab">
          <TabList>
            <Tab value="change">Proposed change</Tab>
            <Tab value="file" data-testid="tab-file">Resulting file</Tab>
            <Tab v-if="pins.length > 0" value="pins" data-testid="tab-pins">Pins</Tab>
          </TabList>
          <TabPanels>
            <TabPanel value="change"><div data-testid="proposal-diff"><DiffText :lines="lines" /></div></TabPanel>
            <TabPanel value="file"><pre class="diff" data-testid="proposal-file">{{ store.proposal.preview.config_proposal.text }}</pre></TabPanel>
            <TabPanel v-if="pins.length > 0" value="pins">
              <div v-for="pin in pins" :key="pin.name" class="pin-row">
                <span>{{ pin.label }}</span>
                <PinSelect
                  :model_value="pin.value" :board_id="board_id" :need="pin.need" :label="pin.label"
                  @commit="(chosen: string | null) => { if (chosen) void store.choose_pin(pin.name, chosen); }"
                />
              </div>
              <p v-if="has_open_pin" role="status">Choose a pin for every line before applying.</p>
            </TabPanel>
          </TabPanels>
        </Tabs>
        <p v-else>The machine definition changes:</p>
        <pre v-if="store.proposal.preview.definition_patch" class="diff">{{ JSON.stringify(store.proposal.preview.definition_patch, null, 2) }}</pre>
      </template>
      <template #footer>
        <Button
          v-for="other in others" :key="other.index" severity="secondary" :label="other.description"
          @click="void store.follow(store.proposal!.finding, other.index)"
        />
        <Button severity="secondary" label="Cancel" data-testid="cancel-proposal" @click="close" />
        <Button :loading="store.is_busy" :disabled="has_open_pin" :label="apply_label" data-testid="apply-proposal" @click="void store.apply()" />
      </template>
    </Dialog>
    <Dialog :visible="store.restart_offer !== null && store.proposal === null" modal header="Restart the board?" :style="{ width: '32rem' }" @update:visible="later">
      <p>The files of {{ store.restart_offer }} changed. The running firmware still uses the previous ones.</p>
      <p v-if="store.message" role="alert">{{ store.message }}</p>
      <p v-if="store.restart_progress" aria-live="polite" data-testid="restart-progress">{{ store.restart_progress }}</p>
      <template #footer>
        <Button severity="secondary" label="Later" data-testid="restart-later" @click="later" />
        <Button :loading="store.is_busy" label="Restart board now" data-testid="restart-now" @click="void store.restart()" />
      </template>
    </Dialog>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Dialog from 'primevue/dialog';
import Tab from 'primevue/tab';
import TabList from 'primevue/tablist';
import TabPanel from 'primevue/tabpanel';
import TabPanels from 'primevue/tabpanels';
import Tabs from 'primevue/tabs';
import { computed, ref, watch } from 'vue';

// Ours
import { use_compatibility_store } from '../../../stores/compatibility';
import DiffText from '../../common/DiffText.vue';
import PinSelect from '../fields/PinSelect.vue';
import { diff_lines } from './diff_lines';
import { proposal_pins } from './proposal_pins';

/** The popup showing a proposed change before it is made, and the offer to restart afterwards. */
const store = use_compatibility_store();

const file = computed(() => store.proposal?.preview.config_proposal?.file ?? null);
const header = computed(() => file.value === null
    ? store.proposal?.finding.title ?? ''
    : `${store.proposal?.finding.title}: change ${file.value} of ${store.proposal?.finding.board_id ?? store.selected_board}`);
const apply_label = computed(() => file.value === null ? 'Change my machine' : `Apply to ${file.value}`);
const KINDS = { add: 'added', remove: 'removed', header: 'header', context: 'same' } as const;
const lines = computed(() => diff_lines(store.proposal?.preview.config_proposal?.unified_diff ?? '').map(line => ({
    kind: KINDS[line.kind],
    text: line.kind === 'header' ? line.text : line.text.slice(1),
})));
/** The finding's other ways out, such as removing the device from the machine. */
const others = computed(() => (store.proposal?.finding.suggestions ?? []).flatMap((item, index) =>
    index !== store.proposal!.suggestion_index && 'description' in item ? [{ index, description: item.description }] : []));

const tab = ref('change');
const board_id = computed(() => store.proposal?.finding.board_id ?? store.selected_board ?? '');
const pins = computed(() => proposal_pins(store.proposal?.preview.config_proposal?.edits ?? []));
const has_open_pin = computed(() => pins.value.some(pin => pin.is_open));
// A new finding starts on the change; a pin that still has to be chosen starts on the Pins tab.
watch(() => store.proposal?.finding.finding_id, () => { tab.value = has_open_pin.value ? 'pins' : 'change'; });

/** Dismisses the proposal; it is not offered again by itself. */
function close(): void {
    store.proposal = null;
}

/** Leaves the restart for later. */
function later(): void {
    store.restart_offer = null;
}
</script>

<style scoped>
.pin-row { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.5rem; margin-bottom: 0.5rem; }
.diff { max-height: 20rem; overflow: auto; border: 1px solid var(--p-content-border-color); border-radius: 6px; padding: 0.5rem; }
.diff .add { color: var(--p-green-600); }
.diff .remove { color: var(--p-red-600); }
.diff .header { color: var(--p-text-muted-color); }
</style>
