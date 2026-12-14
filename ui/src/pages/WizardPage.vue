<template>
  <main class="guided" data-testid="wizard-page">
    <header class="guided__header">
      <div>
        <RouterLink to="/configuration/machines">Machines</RouterLink>
        <h1>{{ wizard.request?.name || 'Guided machine design' }}</h1>
      </div>
      <span v-if="wizard.request" class="guided__draft" role="status">
        {{ wizard.draft_state === 'failed' ? 'Browser draft storage unavailable' :
          wizard.draft_state === 'saving' ? 'Saving local draft' : wizard.recovered ? 'Draft recovered' : 'Draft saved in this browser' }}
      </span>
    </header>
    <p v-if="wizard.is_loading" role="status">Loading the guided design</p>
    <p v-if="wizard.error" role="alert" class="guided__error">{{ wizard.error }}</p>
    <details v-if="wizard.inference_unknowns.length" class="guided__copy" open>
      <summary>Review the inferred copy</summary>
      <p>The original machine is preserved. These answers will create a separate machine.</p>
      <ul><li v-for="unknown in wizard.inference_unknowns" :key="unknown">{{ unknown }}</li></ul>
    </details>
    <div v-if="board_problem" class="guided__error guided__partial-save">
      <p role="alert">The machine was saved. Board creation could not be confirmed. {{ board_problem }}</p>
      <RouterLink to="/configuration/overview">Open saved machine</RouterLink>
      <RouterLink to="/boards">Check Boards</RouterLink>
    </div>
    <div v-if="wizard.request" class="guided__columns">
      <nav class="guided__rail" aria-label="Wizard steps">
        <ol>
          <li v-for="item in WIZARD_STEPS" :key="item.id">
            <RouterLink :to="`${base_route}/${item.id}`" :aria-current="step === item.id ? 'step' : undefined"
              :class="{ 'guided__active': step === item.id }">
              <IconCheck v-if="wizard.request.design.progress.completed_steps.includes(item.id)" :size="16" aria-hidden="true" />
              <span v-else class="guided__rail-dot" aria-hidden="true"></span>
              <span>{{ item.label }}</span>
              <small v-if="finding_count(item.id)" :aria-label="`${finding_count(item.id)} findings`">{{ finding_count(item.id) }}</small>
            </RouterLink>
          </li>
        </ol>
      </nav>
      <section class="guided__question" :aria-labelledby="`guided-step-${step}`">
        <header class="guided__step-title">
          <h2 :id="`guided-step-${step}`">{{ current.label }}</h2>
          <span>{{ index + 1 }} of {{ WIZARD_STEPS.length }}</span>
        </header>
        <p v-if="is_locked_elsewhere" role="status">This wizard is open in another tab.</p>
        <p v-if="evaluation.failure" role="alert" class="guided__error">
          {{ evaluation.failure }} <Button text size="small" label="Retry preview" @click="evaluation.schedule(wizard.request)" />
        </p>
        <WizardPurposeStep v-if="step === 'purpose'" :request="wizard.request" :disabled="disabled"
          @name="rename" @size="part_size" @mass="set_part_mass" @tolerance="set_tolerance" @material="set_material" @enclosed="set_enclosed" />
        <div v-else-if="step === 'tools'" class="guided__fields">
          <SpindleStep :entries="spindles" :model="tool" :disabled="disabled" @tool="select_tool" @parameter="tool_parameter" />
          <label v-if="probe_entry" class="guided__check">
            <input type="checkbox" :checked="probe !== undefined" :disabled="disabled" @change="toggle_probe"> Add a 3D touch probe
          </label>
          <p v-if="probe">Position the probe separately from the spindle in Head layout. Its sensing tip has a fixed height.</p>
          <ImpliedItemsOffer :items="implied" :disabled="disabled" @add="id => add_accessory(id, 'frame')" />
          <ExtraTools :rows="extra_tools" :entries="tool_entries" :disabled="disabled" :can_add="wizard.request?.design.heads[0] !== undefined" @add="add_tool" @remove="remove_tool" @parameter="extra_parameter" />
        </div>
        <WizardLayoutStep v-else-if="step === 'layout'" :head="head" :outline="outline" :tools="layout_tools"
          :proposal="wizard.proposal" :disabled="disabled" :delta_required="requires_triangle" :trim="trim_requested" @style="set_plate_style" @trim="set_plate_trim"
          @plate="plate_dimension" @placement="place_tool"
          @arrange="void wizard.arrange($event)" @accept="wizard.accept_proposal()" />
        <WizardHeightStep v-else-if="step === 'heights'" :value="height" :range="height_range"
          :proposal="wizard.height_proposal" :disabled="disabled || head === undefined" @offset="set_height"
          @solve="solve_heights" @apply="wizard.accept_heights()" />
        <div v-else-if="step === 'architecture'" class="guided__fields">
          <label>
            <span>Architecture</span>
            <select class="p-inputtext p-component" :disabled="disabled" :value="selected_architecture?.id ?? ''" @change="set_architecture">
              <option value="" disabled>Choose an architecture</option>
              <option v-for="entry in architectures" :key="entry.id" :value="entry.id">{{ entry.name }}</option>
            </select>
          </label>
          <p v-if="selected_architecture">{{ selected_architecture.summary }}</p>
          <WizardNumber v-for="parameter in geometry_parameters" :key="parameter.key" :label="`${parameter.label} (${parameter.unit})`"
            :value="architecture_number(parameter.key, parameter.default)" :min="parameter.min" :max="parameter.max"
            :disabled="disabled" @input="set_architecture_number(parameter.key, $event)" />
          <p v-if="moving_tool_delta">The effective tower radius preserves the workspace when you resize the plate. The physical tower locations move to match the hinge offset.</p>
          <p v-if="moving_rotary_delta">The triangle side sets the spacing of the wrist hinges. Changing it changes the workspace.</p>
          <details v-if="moving_tool_delta">
            <summary>Arm dimensions and stiffness inputs</summary>
            <p>Use measured dimensions or supplier data. Enter zero for an unknown value.</p>
            <WizardNumber v-for="field in delta_linkage_fields" :key="field.key" :label="field.label"
              :value="head?.delta_linkage?.[field.key] ?? 0" :min="0" :disabled="disabled"
              @input="set_delta_linkage(field.key, $event)" />
          </details>
          <label>
            <span>Frame class</span>
            <select class="p-inputtext p-component" :disabled="disabled"
              :value="wizard.request.design.frame_class ?? 'medium'" @change="set_frame">
              <option value="light">Light</option>
              <option value="medium">Medium</option>
              <option value="heavy">Heavy</option>
            </select>
          </label>
          <p v-if="frame">{{ frame.material }}, {{ frame.section_mm.join(' × ') }} mm section.</p>
          <WizardCapabilityChart v-for="chart in frame_charts" :key="chart.id" :chart="chart"
            :x_label="is_workspace_chart(chart.id) ? 'Height' : 'Span'"
            :y_label="is_workspace_chart(chart.id) ? 'Radius' : chart.id === 'gantry_beam_stiffness' ? 'Stiffness' : 'Load'"
            :current_x="chart.operating_x ?? wizard.request.design.purpose.part_size_mm[2]" />
          <WizardEstimates :estimates="architecture_estimates" />
        </div>
        <div v-else-if="step === 'axes'">
        <WizardTravelStep :mode="travel_mode" :axes="travel_axes" :tower_stroke="tower_stroke"
          :rotary_calibration="rotary_calibration" :entries="wizard.catalogue?.entries ?? []" :proposal="wizard.axis_proposal"
          :estimates="axis_estimates" :axis_designs="evaluation.result?.axis_choices ?? wizard.request.design.axes" :disabled="disabled" @part="choose_part" @endstop="choose_endstop" @travel="set_travel" @parameter="set_architecture_number"
          @compare="void wizard.compare_axis($event)" @apply="wizard.accept_axis" />
          <WizardCapabilityChart v-for="chart in screw_charts" :key="chart.id" :chart="chart" x_label="Length"
            y_label="Speed" :current_x="chart.operating_x ?? 0" />
          <WizardMassChart v-for="chart in mass_charts" :key="chart.id" :chart="chart" />
        </div>
        <WizardAccessoriesStep v-else-if="step === 'accessories'" :entries="accessory_entries" :placed="placed_accessories"
          :disabled="disabled" @add="add_accessory" @remove="remove_accessory" @move="move_accessory" @place="place_accessory" />
        <WizardMaterialStep v-else-if="step === 'material'" :model="wizard.request?.design.first_workpiece" :starting_tool="wizard.request?.design.starting_tool" @save="create => wizard.edit(next => { next.design.first_workpiece = create; })" @tool="id => wizard.edit(next => { next.design.starting_tool = id; })" />
        <WizardElectronicsStep v-else-if="step === 'electronics'" :auto_assign="wizard.request.design.electronics.auto_assign"
          :keys="pin_keys" :values="pin_values" :disabled="disabled" @auto="set_auto_pins" @pin="set_pin" />
        <WizardReviewStep v-else :ready="evaluation.result?.ready === true" :rows="review_rows" :request="wizard.request" :wiring="evaluation.result?.wiring ?? null" :entries="wizard.catalogue?.entries ?? []" :can_template="wizard.revision === null" :can_save="can_save" @template="void save('template')">
          <WizardMergeReview v-if="wizard.revision !== null" :fields="wizard.merge_fields" :choices="wizard.merge_choices"
            :error="wizard.merge_error" :loading="wizard.is_reviewing_merge" :disabled="!is_ready"
            @review="void wizard.review_merge()" @choose="wizard.choose_merge" @reload="void wizard.open(design_id)" />
        </WizardReviewStep>
        <footer class="guided__actions">
          <Button size="small" text label="Undo" :disabled="disabled || !wizard.can_undo" @click="wizard.undo()" />
          <Button size="small" text label="Redo" :disabled="disabled || !wizard.can_redo" @click="wizard.redo()" />
          <div class="guided__navigation">
            <RouterLink v-if="previous" class="p-button p-component p-button-outlined" :to="`${base_route}/${previous.id}`">Back</RouterLink>
            <Button v-if="next" label="Next" :disabled="disabled" @click="void advance()" />
            <Button v-else :label="wizard.revision === null ? 'Create machine' : 'Save machine'"
              :loading="saving_action === 'machine'" :disabled="!can_save" @click="void save('machine')" />
            <Button v-if="next === undefined && wizard.revision === null" outlined label="Create machine and board"
              :loading="saving_action === 'board'" :disabled="!can_save" @click="void save('board')" />
          </div>
        </footer>
        <WizardFindings :findings="evaluation.result?.findings ?? []"
          :definition_findings="evaluation.result?.definition_findings ?? []" :base_route="base_route"
          :steps="steps" :disabled="disabled || evaluation.is_stale" @toggle="wizard.toggle_acknowledgement($event)" />
      </section>
      <ErrorBoundary label="Guided machine preview">
        <WizardPreviewPanel :result="evaluation.result" :stale="evaluation.is_stale" />
      </ErrorBoundary>
    </div>
  </main>
</template>

<script setup lang="ts">
// External
import { IconCheck } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';

// Ours
import type { CatalogueValue, DeltaHeadLinkage, HeadDesign } from '@shared-types/generated';
import ErrorBoundary from '../components/ErrorBoundary.vue';
import WizardMaterialStep from '../components/wizard/steps/WizardMaterialStep.vue';
import WizardReviewStep from '../components/wizard/steps/WizardReviewStep.vue';
import SpindleStep from '../components/wizard/steps/SpindleStep.vue';
import { is_head_tool } from '../composables/use_extra_tools';
import { use_purpose } from '../composables/use_purpose';
import { use_accessories } from '../composables/use_accessories';
import { use_axis_choices } from '../composables/use_axis_choices';
import { use_extra_tools } from '../composables/use_extra_tools';
import { use_head_plate } from '../composables/use_head_plate';
import ImpliedItemsOffer from '../components/wizard/steps/ImpliedItemsOffer.vue';
import ExtraTools from '../components/wizard/steps/ExtraTools.vue';
import WizardHeightStep from '../components/wizard/steps/WizardHeightStep.vue';
import WizardLayoutStep from '../components/wizard/steps/WizardLayoutStep.vue';
import WizardPurposeStep from '../components/wizard/steps/WizardPurposeStep.vue';
import WizardAccessoriesStep from '../components/wizard/steps/WizardAccessoriesStep.vue';
import WizardElectronicsStep from '../components/wizard/steps/WizardElectronicsStep.vue';
import WizardTravelStep from '../components/wizard/steps/WizardTravelStep.vue';
import { WIZARD_STEPS, wizard_step } from '../components/wizard/steps/registry';
import WizardCapabilityChart from '../components/wizard/WizardCapabilityChart.vue';
import WizardMassChart from '../components/wizard/WizardMassChart.vue';
import WizardEstimates from '../components/wizard/WizardEstimates.vue';
import WizardFindings from '../components/wizard/WizardFindings.vue';
import WizardMergeReview from '../components/wizard/WizardMergeReview.vue';
import WizardNumber from '../components/wizard/WizardNumber.vue';
import WizardPreviewPanel from '../components/wizard/WizardPreviewPanel.vue';
import { use_definition_lock } from '../composables/use_definition_lock';
import { use_definition_library_store } from '../stores/definition_library';
import { use_services } from '../services';
import { save_template } from '../composables/use_design_exports';
import { NEW_DESIGN, use_wizard_design } from '../stores/wizard_design';
import { use_wizard_evaluation } from '../stores/wizard_evaluation';
const route = useRoute();
const router = useRouter();
const wizard = use_wizard_design();
const services = use_services();
const evaluation = use_wizard_evaluation();
const { rename, part_size, set_part_mass, set_tolerance, set_material, set_enclosed } = use_purpose(wizard);
const library = use_definition_library_store();
const AXIS_NAMES = ['x', 'y', 'z'] as const;
const ARCHITECTURE_IDS = ['router_gantry_single_y', 'fixed_gantry_moving_table', 'c_frame_column_mill',
    'linear_delta_tool_moving', 'linear_delta_part_moving', 'rotary_delta_tool_moving', 'rotary_delta_part_moving'];
const PROBE_ID = 'probe_touch_3d';
const steps = WIZARD_STEPS.map(item => item.id);
const design_id = computed(() => String(route.params.definition_id ?? NEW_DESIGN));
const base_route = computed(() => `/configuration/wizard/${encodeURIComponent(design_id.value)}`);
const step = computed(() => wizard_step(String(route.params.step_id ?? 'purpose')));
const index = computed(() => WIZARD_STEPS.findIndex(item => item.id === step.value));
const current = computed(() => WIZARD_STEPS[index.value] ?? WIZARD_STEPS[0]);
const [previous, next] = [computed(() => WIZARD_STEPS[index.value - 1]), computed(() => WIZARD_STEPS[index.value + 1])];
const is_locked_elsewhere = use_definition_lock(design_id);
const board_problem = ref<string | null>(null);
const saving_action = ref<'machine' | 'board' | 'template' | null>(null);
const disabled = computed(() => wizard.is_loading || wizard.is_saving || saving_action.value !== null || is_locked_elsewhere.value || board_problem.value !== null);
const is_ready = computed(() => !disabled.value && !evaluation.is_stale && evaluation.result?.ready === true);
const can_save = computed(() => is_ready.value && (wizard.revision === null || (wizard.merge_fields !== null && !wizard.is_reviewing_merge)));
const spindles = computed(() => wizard.catalogue?.entries.filter(is_head_tool) ?? []);
const tool = computed(() => wizard.request?.design.tools.find(row => spindles.value.some(entry => entry.id === row.catalogue_id)));
const selected_tool = computed(() => spindles.value.find(entry => entry.id === tool.value?.catalogue_id));
const { choose_part, choose_endstop } = use_axis_choices(wizard, () => evaluation.result?.axis_choices ?? []);
const { accessory_entries, placed: placed_accessories, implied, add_accessory, remove_accessory, move_accessory, place_accessory } = use_accessories(wizard);
const { tool_entries, extra_tools, add_tool, remove_tool, extra_parameter } = use_extra_tools(wizard, () => tool.value?.tool_instance_id, PROBE_ID);
const probe_entry = computed(() => wizard.catalogue?.entries.find(entry => entry.id === PROBE_ID));
const probe = computed(() => wizard.request?.design.tools.find(row => row.catalogue_id === PROBE_ID));
const { layout_tools, trim_requested, set_plate_trim } = use_head_plate(wizard, {
    head_tool: tool, head_tool_name: computed(() => selected_tool.value?.name), probe, extra_tools, entries: tool_entries,
});
const head = computed(() => wizard.request?.design.heads[0]);
const outline = computed(() => evaluation.result?.plate_outlines.find(item => item.head_id === head.value?.head_id));
const height = computed(() => head.value?.heights.find(row => row.tool_instance_id === tool.value?.tool_instance_id)?.offset_mm ?? 0);
const height_range = computed(() => selected_tool.value?.head?.adjustment_mm);
const architectures = computed(() => wizard.catalogue?.entries.filter(entry => ARCHITECTURE_IDS.includes(entry.id)) ?? []);
const selected_architecture = computed(() => architectures.value.find(entry => entry.id === wizard.request?.design.architecture?.catalogue_id));
const moving_tool_delta = computed(() => selected_architecture.value?.id === 'linear_delta_tool_moving');
const moving_rotary_delta = computed(() => selected_architecture.value?.id === 'rotary_delta_tool_moving');
const requires_triangle = computed(() => moving_tool_delta.value || moving_rotary_delta.value);
const geometry_parameters = computed(() => {
    const keys = moving_rotary_delta.value
        ? ['base_side_mm', 'base_wrist_z0_mm', 'upper_arm_mm', 'forearm_mm', 'min_angle_deg', 'max_angle_deg']
        : ['arm_length_mm', 'tower_radius_mm'];
    return selected_architecture.value?.params.filter(parameter => keys.includes(parameter.key)) ?? [];
});
const travel_mode = computed(() => moving_rotary_delta.value ? 'rotary_delta' : moving_tool_delta.value ? 'linear_delta' : 'cartesian');
const travel_axes = computed(() => AXIS_NAMES.map((id, index) => ({ id, value: axis_travel(id, index) })));
const rotary_calibration = computed(() => selected_architecture.value?.params
    .filter(parameter => ['home_angle_deg', 'steps_per_degree'].includes(parameter.key))
    .map(({ key, label, unit, default: fallback, min, max }) => ({
        key, label: `${label} (${unit})`, value: architecture_number(key, fallback), min, max,
    })) ?? []);
const delta_linkage_fields: Array<{ key: keyof DeltaHeadLinkage; label: string }> = [
    { key: 'rod_diameter_mm', label: 'Rod outer diameter (mm)' },
    { key: 'hinge_spacing_mm', label: 'Hinge pair spacing (mm)' },
    { key: 'rod_area_mm2', label: 'Rod material section (mm²)' },
    { key: 'rod_modulus_gpa', label: 'Rod axial modulus (GPa)' },
];
const frame = computed(() => selected_architecture.value?.architecture?.frame_classes.find(option => option.class === (wizard.request?.design.frame_class ?? 'medium')));
const tower_stroke = computed(() => {
    const tower = evaluation.result?.kinematic_tree.joints.find(joint => 'delta_carriage' in joint.value_source);
    const bounds = tower?.limits;
    return architecture_number('tower_travel_mm', (bounds == null ? 0 : bounds[1] - bounds[0]));
});
const architecture_estimates = computed(() => evaluation.result?.estimates.filter(estimate => estimate.axis === null) ?? []);
const axis_estimates = computed(() => evaluation.result?.estimates.filter(estimate => estimate.axis !== null) ?? []);
const pin_keys = computed(() => {
    const standard = moving_tool_delta.value
        ? ['endstop.x.max', 'endstop.y.max', 'endstop.z.max']
        : ['endstop.x.min', 'endstop.y.min', moving_rotary_delta.value ? 'endstop.z.min' : 'endstop.z.max'];
    if (tool.value !== undefined) standard.push(`tool.${tool.value.tool_instance_id}.enable`, `tool.${tool.value.tool_instance_id}.speed`);
    if (probe.value !== undefined) standard.push(`tool.${probe.value.tool_instance_id}.trigger`);
    return [...new Set([...standard, ...Object.keys(evaluation.result?.wiring?.pin_assignments ?? {})])];
});
watch(design_id, id => {
    board_problem.value = null;
    void wizard.open(id);
}, { immediate: true });
watch(() => wizard.request, body => evaluation.schedule(body), { immediate: true });
watch(step, value => {
    if (!disabled.value) wizard.visit(value);
});
watch([step, () => head.value?.head_id], ([value, head_id]) => {
    if (value === 'heights' && head_id !== undefined) solve_heights(false);
});
watch([step, is_ready], ([value, ready]) => {
    if (value === 'review' && ready && wizard.revision !== null && wizard.merge_fields === null
        && wizard.merge_error === null) void wizard.review_merge();
}, { immediate: true });
onBeforeUnmount(() => {
    wizard.close();
    evaluation.schedule(null);
});

/** Counts present findings on a step. */
function finding_count(id: string): number {
    return evaluation.result?.findings.filter(finding => finding.step === id).length ?? 0;
}

/** Selects a new head tool and starts with its own parameter defaults. */
function select_tool(id: string): void {
    const active = tool.value?.tool_instance_id;
    if (!spindles.value.some(entry => entry.id === id)) return;
    wizard.edit(next => {
        const existing = next.design.tools.find(row => row.tool_instance_id === active);
        const head = next.design.heads[0];
        if (existing === undefined && head !== undefined) {
            next.design.tools.unshift({ tool_instance_id: 'spindle', catalogue_id: id, params: {}, mounting: { head: { head_id: head.head_id } } });
        } else if (existing !== undefined && existing.catalogue_id !== id) {
            existing.catalogue_id = id;
            existing.params = {};
            for (const key of Object.keys(next.design.electronics.pin_assignments)) {
                if (key.startsWith(`tool.${existing.tool_instance_id}.`)) delete next.design.electronics.pin_assignments[key];
            }
        }
    });
}

/** Updates a single spindle parameter. */
function tool_parameter(key: string, value: CatalogueValue): void {
    const id = tool.value?.tool_instance_id;
    wizard.edit(next => {
        const existing = next.design.tools.find(row => row.tool_instance_id === id);
        if (existing !== undefined) existing.params[key] = value;
    });
}

/** Adds or removes the one guided probe and its own placement and wiring. */
function toggle_probe(event: Event): void {
    if (!(event.target instanceof HTMLInputElement)) return;
    const enabled = event.target.checked;
    const old = probe.value;
    wizard.edit(next => {
        const head = next.design.heads[0];
        if (head === undefined) return;
        if (enabled && old === undefined) {
            next.design.tools.push({ tool_instance_id: 'touch_probe', catalogue_id: PROBE_ID, params: {}, mounting: { head: { head_id: head.head_id } } });
        } else if (!enabled && old !== undefined) {
            const id = old.tool_instance_id;
            next.design.tools = next.design.tools.filter(row => row.tool_instance_id !== id);
            head.placements = head.placements.filter(row => row.tool_instance_id !== id);
            head.heights = head.heights.filter(row => row.tool_instance_id !== id);
            delete next.design.electronics.pin_assignments[`tool.${id}.trigger`];
        }
    });
}

const TRIANGLE_CENTRE_RATIO = Math.sqrt(3) / 6;

/** Resizes the plate, keeping triangular tool offsets relative to the effector centre. */
function plate_dimension(field: 'width' | 'depth' | 'side', value: number): void {
    wizard.edit(next => {
        const head = next.design.heads[0];
        const shape = head?.plate.shape;
        if (head === undefined || shape === undefined || typeof shape === 'string') return;
        if (field === 'side' && 'delta_triangle' in shape) {
            shift_placements(head, (value - shape.delta_triangle.side) * TRIANGLE_CENTRE_RATIO);
            shape.delta_triangle.side = value;
        } else if (field !== 'side' && 'rectangle' in shape) shape.rectangle[field] = value;
    });
}

/** Shifts the stored layout datum while keeping physical tool offsets. */
function shift_placements(head: HeadDesign, amount_mm: number): void {
    for (const placement of head.placements) placement.position_mm[1] += amount_mm;
}

/** Changes the provisional plate shape with the current tool offsets preserved. */
function apply_plate_style(head: HeadDesign | undefined, triangle: boolean): void {
    const shape = head?.plate.shape;
    if (head === undefined || shape === undefined || typeof shape === 'string') return;
    if (triangle && 'rectangle' in shape) {
        const side = Math.max(shape.rectangle.width, Math.sqrt(3) * shape.rectangle.depth);
        shift_placements(head, side * TRIANGLE_CENTRE_RATIO - shape.rectangle.depth / 2);
        head.plate.shape = { delta_triangle: { side } };
    } else if (!triangle && 'delta_triangle' in shape) {
        const { side } = shape.delta_triangle;
        const depth = side / Math.sqrt(3);
        head.plate.shape = { rectangle: { width: side, depth } };
    }
}

/** Switches the plate before the architecture has been chosen. */
function set_plate_style(triangle: boolean): void {
    wizard.edit(next => apply_plate_style(next.design.heads[0], triangle));
}

/** Stores a measured or supplier-specified linkage input. */
function set_delta_linkage(field: keyof DeltaHeadLinkage, value: number): void {
    if (value < 0) return;
    wizard.edit(next => {
        const head = next.design.heads[0];
        if (head === undefined) return;
        head.delta_linkage ??= { rod_diameter_mm: null, hinge_spacing_mm: null, rod_area_mm2: null, rod_modulus_gpa: null };
        head.delta_linkage[field] = value > 0 ? value : null;
    });
}

/** Moves the tool in the plane of the head. */
function place_tool(id: string, position: [number, number]): void {
    wizard.edit(next => {
        const head = next.design.heads[0];
        const tool = next.design.tools.find(row => row.tool_instance_id === id);
        if (head === undefined || tool === undefined) return;
        const placed = head.placements.find(row => row.tool_instance_id === tool.tool_instance_id);
        if (placed !== undefined) placed.position_mm = position;
        else head.placements.push({ tool_instance_id: tool.tool_instance_id, position_mm: position, rotation_deg: 0, side: 'front' });
    });
}

/** Requests plane and clearance calculations for the selected head. */
function solve_heights(keep_height: boolean): void {
    if (head.value === undefined) return;
    const pinned = keep_height && tool.value !== undefined ? [tool.value.tool_instance_id] : [];
    void wizard.solve_heights(head.value.head_id, pinned);
}

/** Changes the height adjustment, keeping any previously selected mechanism. */
function set_height(value: number): void {
    const id = tool.value?.tool_instance_id;
    wizard.edit(next => {
        const head = next.design.heads[0];
        const tool = next.design.tools.find(row => row.tool_instance_id === id);
        if (head === undefined || tool === undefined) return;
        const placed = head.heights.find(row => row.tool_instance_id === tool.tool_instance_id);
        if (placed !== undefined) placed.offset_mm = value;
        else head.heights.push({ tool_instance_id: tool.tool_instance_id, offset_mm: value, forced: false, lifter: null });
    });
}

/** Uses the chosen topology's defaults and carries across explicit travel. */
function set_architecture(event: Event): void {
    const id = event.target instanceof HTMLSelectElement ? event.target.value : '';
    if (!architectures.value.some(entry => entry.id === id)) return;
    wizard.edit(next => {
        const previous = next.design.architecture;
        const rotary = id === 'rotary_delta_tool_moving';
        const was_rotary = previous?.catalogue_id === 'rotary_delta_tool_moving';
        const travel = rotary === was_rotary
            ? Object.entries(previous?.params ?? {}).filter(([key]) => ['travel_x_mm', 'travel_y_mm', 'travel_z_mm'].includes(key)) : [];
        const coupled = id === 'linear_delta_tool_moving';
        const was_coupled = previous?.catalogue_id === 'linear_delta_tool_moving';
        const head = next.design.heads[0];
        if (rotary && head !== undefined && typeof head.plate.shape !== 'string' && 'rectangle' in head.plate.shape) {
            const side = 131.636; // Pinned firmware's default effector triangle.
            shift_placements(head, side * TRIANGLE_CENTRE_RATIO - head.plate.shape.rectangle.depth / 2);
            head.plate.shape = { delta_triangle: { side } };
        } else if (coupled || was_coupled || was_rotary) {
            apply_plate_style(head, coupled || rotary);
        }
        next.design.axes = rotary ? [] : next.design.axes.filter(axis => coupled === (axis.axis_group === 'towers'));
        next.design.architecture = { catalogue_id: id, params: Object.fromEntries(travel) };
    });
}

/** Screw speed charts belong to the Travel step, where the drive is chosen; the others to the frame. */
const screw_charts = computed(() => (evaluation.result?.charts ?? []).filter(chart => chart.id.startsWith('screw_')));
/** Moving mass of each part, per axis, shown with the axis choices. */
const mass_charts = computed(() => (evaluation.result?.charts ?? []).filter(chart => chart.id.startsWith('moving_mass_parts_')));
const frame_charts = computed(() => (evaluation.result?.charts ?? []).filter(chart =>
    !chart.id.startsWith('screw_') && !chart.id.startsWith('moving_mass_parts_')));

/** Identifies charts whose lengths describe the tool workspace. */
function is_workspace_chart(id: string): boolean {
    return id === 'delta_workspace_radius' || id === 'rotary_delta_workspace_radius';
}

/** Reads the current architecture answer, falling back to the catalogue default. */
function architecture_number(key: string, default_value: CatalogueValue): number {
    const value = wizard.request?.design.architecture?.params[key] ?? default_value;
    return typeof value === 'number' ? value : 0;
}

/** Applies an editable architecture dimension. */
function set_architecture_number(key: string, value: number): void {
    wizard.edit(next => {
        if (next.design.architecture !== null) next.design.architecture.params[key] = value;
    });
}

/** Applies a selected catalogue frame class. */
function set_frame(event: Event): void {
    const value = event.target instanceof HTMLSelectElement ? event.target.value : null;
    if (value !== 'light' && value !== 'medium' && value !== 'heavy') return;
    wizard.edit(next => { next.design.frame_class = value; });
}

/** Reads the entered or generated travel. */
function axis_travel(axis: typeof AXIS_NAMES[number], axis_index: number): number {
    const explicit_axis = wizard.request?.design.axes.find(row => row.axis_group === axis);
    const explicit = wizard.request?.design.architecture?.params[`travel_${axis}_mm`];
    const fallback = selected_architecture.value?.params.find(param => param.key === `travel_${axis}_mm`)?.default;
    return explicit_axis?.travel_mm ?? (typeof explicit === 'number' ? explicit : evaluation.result?.capability?.travel_mm[axis_index] ?? (typeof fallback === 'number' ? fallback : 0));
}

/** Edits either an explicit axis or the architecture's initial travel. */
function set_travel(axis: typeof AXIS_NAMES[number], value: number): void {
    wizard.edit(next => {
        const explicit = next.design.axes.find(row => row.axis_group === axis);
        if (explicit !== undefined) explicit.travel_mm = value;
        else if (next.design.architecture !== null) next.design.architecture.params[`travel_${axis}_mm`] = value;
    });
}

/** Updates the choice to fill unused Prime pins. */
function set_auto_pins(value: boolean): void {
    wizard.edit(next => { next.design.electronics.auto_assign = value; });
}

/** Stores an explicit pin, or returns it to automatic assignment when cleared. */
function set_pin(key: string, value: string): void {
    wizard.edit(next => {
        if (value) next.design.electronics.pin_assignments[key] = value;
        else delete next.design.electronics.pin_assignments[key];
    });
}

/** Explicit pins first, then the pins the evaluation chose. */
const pin_values = computed(() => Object.fromEntries(pin_keys.value.map(key => [key,
    wizard.request?.design.electronics.pin_assignments[key] ?? evaluation.result?.wiring?.pin_assignments[key]])));

const review_rows = computed<[string, string | undefined][]>(() => evaluation.result?.definition_preview ? [
    ['Architecture', selected_architecture.value?.name],
    ['Head tool', selected_tool.value?.name],
    ['First workpiece', wizard.request?.design.first_workpiece?.shape.kind ?? 'none'],
    ...(probe.value ? [['Probe', probe_entry.value?.name] as [string, string | undefined]] : []),
    ['Travel', `${AXIS_NAMES.map(axis_travel).join(' × ')} mm`],
] : []);

/** Marks the current step visited and follows the address of the next. */
async function advance(): Promise<void> {
    if (next.value === undefined) return;
    wizard.visit(next.value.id, step.value);
    await router.push(`${base_route.value}/${next.value.id}`);
}

/** Opens the saved machine, the new card's configuration, or the partial result. */
async function save(action: 'machine' | 'board' | 'template'): Promise<void> {
    if (!can_save.value) return;
    const id = wizard.revision === null ? evaluation.result?.definition_preview?.machine_id : design_id.value;
    if (id === undefined) return;
    const source = design_id.value;
    saving_action.value = action;
    try {
        const saved = await wizard.save(id, action === 'board');
        if (saved === null || route.name !== 'wizard' || design_id.value !== source) return;
        const refusal = action === 'template' ? await save_template(services, saved.machine_id, wizard.request?.name) : null;
        if (refusal !== null) { wizard.error = refusal; return; }
        await library.refresh();
        if (route.name !== 'wizard' || design_id.value !== source) return;
        library.activate(saved.machine_id);
        if (saved.board_error !== null) {
            board_problem.value = saved.board_error;
            return;
        }
        if (saved.board_id !== null) {
            await router.push({ name: 'board_detail', params: { board_id: saved.board_id }, query: { tab: 'config' } });
        } else {
            await router.push('/configuration/overview');
        }
    } finally {
        saving_action.value = null;
    }
}
</script>

<style scoped>
.guided { max-width: 90rem; margin-inline: auto; }
.guided__header { display: flex; justify-content: space-between; gap: .75rem; align-items: end; margin-bottom: 1.15rem; }
.guided__header a { font-size: .86rem; }
.guided__header h1 { margin: .35rem 0 0; font-size: clamp(1.45rem, 3vw, 2rem); overflow-wrap: anywhere; }
.guided__draft, .guided__step-title > span { color: var(--p-text-muted-color); font-size: .83rem; }
.guided__columns { display: grid; grid-template-columns: minmax(9rem, 12rem) minmax(17rem, 1fr) minmax(18rem, 1.12fr); gap: 1.3rem; align-items: start; }
.guided__columns > * { min-width: 0; }
.guided__rail ol { list-style: none; margin: 0; padding: 0; display: grid; gap: .2rem; }
.guided__rail a { display: grid; grid-template-columns: 1rem 1fr auto; gap: .45rem; align-items: center; padding: .6rem .5rem; border-radius: .45rem; color: var(--p-text-color); text-decoration: none; font-size: .88rem; }
.guided__rail-dot { width: .44rem; height: .44rem; border: 1px solid currentColor; border-radius: 50%; margin-left: .24rem; opacity: .7; }
.guided__rail a:hover { background: var(--p-content-hover-background); }
.guided__rail .guided__active { color: var(--p-primary-color); background: var(--p-content-hover-background); font-weight: 650; }
.guided__rail small { color: var(--p-orange-400); font-size: .76rem; }
.guided__question { display: grid; align-content: start; gap: 1rem; padding: 1rem; border: 1px solid var(--p-content-border-color); background: var(--p-content-background); border-radius: .65rem; }
.guided__step-title, .guided__actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .5rem; }
.guided__step-title h2 { margin: 0; font-size: 1.18rem; }
.guided__actions { justify-content: start; border-top: 1px solid var(--p-content-border-color); padding-top: .65rem; }
.guided__navigation { margin-left: auto; display: flex; flex-wrap: wrap; gap: .4rem; }
.guided__navigation a { text-decoration: none; }
.guided__fields, .guided__fields label { display: grid; gap: .5rem; }
.guided__fields .guided__check { display: flex; align-items: center; gap: .35rem; }
.guided__fields p { margin: 0; }
.guided__fields input, .guided__fields select { min-width: 0; }
.guided__error { color: var(--p-orange-400); }
.guided__partial-save a { margin-right: 1rem; }
.guided__copy { margin-bottom: 1rem; }
.guided__copy summary { cursor: pointer; }
@media (max-width: 66rem) {
    .guided__columns { grid-template-columns: minmax(0, 1fr) minmax(17rem, .9fr); }
    .guided__rail { grid-column: 1 / -1; }
    .guided__rail ol { grid-template-columns: repeat(auto-fit, minmax(6.7rem, 1fr)); }
}
@media (max-width: 46rem) {
    .guided__columns { grid-template-columns: minmax(0, 1fr); gap: 1rem; }
    .guided__header { align-items: start; }
}
</style>
