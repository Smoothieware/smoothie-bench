<template>
  <Dialog v-model:visible="is_open" modal header="New machine from a template" :style="{ width: '56rem' }" :breakpoints="{ '960px': '95vw' }">
    <form class="picker" data-testid="template-picker" @submit.prevent="void confirm()">
      <label class="picker__field">
        <span>Search</span>
        <InputText v-model="search" data-testid="template-search" placeholder="mill, printer, delta" />
      </label>
      <ul class="picker__grid" role="radiogroup" aria-label="Template">
        <li v-for="template in matches" :key="template.template_id">
          <button
            type="button" role="radio" class="picker__card" data-testid="template-card"
            :aria-checked="template.template_id === chosen" @click="choose(template)"
          >
            <img v-if="!broken.has(template.template_id)" :src="picture_url(template.template_id)" alt="" @error="picture_failed(template.template_id)">
            <span v-else class="picker__placeholder"><IconCube :size="32" /></span>
            <strong>{{ template.name }}</strong>
            <span>{{ template.description }}</span>
            <small>{{ words(template.kinematics) }}, {{ template.axes.join(' ').toUpperCase() }}</small>
            <small>{{ template.processes.map(words).join(', ') }}</small>
          </button>
        </li>
      </ul>
      <p v-if="matches.length === 0" role="status">No template matches.</p>
      <label class="picker__field">
        <span>Name of the new machine</span>
        <InputText v-model="name" data-testid="template-name" maxlength="80" />
      </label>
      <p v-if="library.error_message" role="alert"><IconAlertTriangle :size="16" /> {{ library.error_message }}</p>
      <div class="picker__actions">
        <Button type="button" severity="secondary" label="Cancel" @click="is_open = false" />
        <Button type="submit" label="Create" data-testid="template-create" :disabled="!can_create" :loading="library.is_busy" />
      </div>
    </form>
  </Dialog>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconCube } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Dialog from 'primevue/dialog';
import InputText from 'primevue/inputtext';
import { computed, reactive, ref } from 'vue';

// Ours
import type { TemplateSummary } from '@shared-types/generated';
import { words } from '../../format/words';
import { use_services } from '../../services';
import { use_definition_library_store } from '../../stores/definition_library';

const is_open = defineModel<boolean>('visible', { required: true });
const emit = defineEmits<{ created: [machine_id: string] }>();

const library = use_definition_library_store();
const services = use_services();
const search = ref('');
const chosen = ref<string | null>(null);
const name = ref('');
/** Templates whose picture could not be loaded. */
const broken = reactive(new Set<string>());

/** Failed loads per template; a busy renderer answers 429, so a picture is retried before the placeholder shows. */
const attempts = reactive(new Map<string, number>());
const MAX_PICTURE_ATTEMPTS = 5;
const RETRY_DELAY_MS = 1500;

/** Address of a template picture; the attempt number defeats the browser's cached failure. */
function picture_url(template_id: string): string {
    const base = services.definitions.thumbnail_url(template_id);
    const attempt = attempts.get(template_id) ?? 0;
    return attempt === 0 ? base : `${base}${base.includes('?') ? '&' : '?'}attempt=${attempt}`;
}

/** Retries a failed picture after a delay, then falls back to the placeholder. */
function picture_failed(template_id: string): void {
    const attempt = (attempts.get(template_id) ?? 0) + 1;
    if (attempt >= MAX_PICTURE_ATTEMPTS) {
        broken.add(template_id);
        return;
    }
    setTimeout(() => attempts.set(template_id, attempt), RETRY_DELAY_MS * attempt);
}

const matches = computed(() => {
    const needle = search.value.trim().toLowerCase();
    return library.templates.filter(template => [
        template.name, template.description, template.kinematics, ...template.tags, ...template.processes,
    ].join(' ').toLowerCase().includes(needle));
});
const can_create = computed(() => chosen.value !== null && name.value.trim() !== '' && !library.is_read_only);

/** Picks a template and proposes its name. */
function choose(template: TemplateSummary): void {
    const previous = library.templates.find(item => item.template_id === chosen.value)?.name;
    if (name.value.trim() === '' || name.value === previous) {
        name.value = template.name;
    }
    chosen.value = template.template_id;
}

/** Creates the machine. */
async function confirm(): Promise<void> {
    if (!can_create.value || chosen.value === null) {
        return;
    }
    const created = await library.create_from_template({ template_id: chosen.value, name: name.value.trim() });
    if (created !== null) {
        is_open.value = false;
        chosen.value = null;
        name.value = '';
        emit('created', created);
    }
}
</script>

<style>
.picker { display: flex; flex-direction: column; gap: 0.75rem; }
.picker__field { display: flex; flex-direction: column; gap: 0.25rem; }
.picker__grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr)); gap: 0.6rem; max-height: 50vh; overflow: auto; margin: 0; padding: 2px; list-style: none; }
.picker__card { display: flex; flex-direction: column; gap: 0.25rem; width: 100%; height: 100%; padding: 0.6rem; text-align: left; font: inherit; cursor: pointer; color: var(--p-text-color); background: var(--p-content-background); border: 1px solid var(--p-content-border-color); border-radius: 6px; }
.picker__card[aria-checked='true'] { border-color: var(--p-primary-color); box-shadow: 0 0 0 1px var(--p-primary-color); }
.picker__card img, .picker__placeholder { width: 100%; height: 6rem; object-fit: contain; display: flex; align-items: center; justify-content: center; }
.picker__card small { color: var(--p-text-muted-color); }
.picker__actions { display: flex; justify-content: flex-end; gap: 0.5rem; }
</style>
