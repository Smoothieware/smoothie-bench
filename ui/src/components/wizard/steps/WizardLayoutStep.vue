<template>
  <div class="head-layout">
    <label class="head-layout__shape">
      <input type="checkbox" :checked="triangle !== null" :disabled="disabled || (delta_required && triangle !== null)" @change="set_style">
      Use a triangular delta plate
    </label>
    <label class="head-layout__shape">
      <input type="checkbox" data-testid="plate-trim" :checked="trim" :disabled="disabled" @change="set_trim">
      Trim the plate around the tools
    </label>
    <p v-if="trim && outline" class="head-layout__datum" role="status" data-testid="plate-trim-state">
      {{ outline.trimmed ? 'The drawing shows the trimmed outline.' : 'The drawing shows the full plate: the trimmed outline is only computed for rectangular plates that carry a tool. The request is saved with the design.' }}
    </p>
    <svg v-if="outline && outline.perimeter_mm.length" ref="diagram" class="head-layout__drawing" :viewBox="view_box"
      role="img" aria-label="Head plate and tool footprints in millimetres">
      <polygon class="head-layout__plate" :points="points(plate_polygon)" />
      <line v-if="rectangle" class="head-layout__mount" :x1="outline.perimeter_mm[0]?.[0]" :x2="outline.perimeter_mm[1]?.[0]" y1="0" y2="0" />
      <polygon v-if="outline.hinge_window_mm?.length" class="head-layout__hinges" :points="points(outline.hinge_window_mm)" />
      <circle v-if="triangle" class="head-layout__centre" cx="0" :cy="-triangle_centre" r="2"><title>Effector centre</title></circle>
      <g v-for="footprint in outline.footprints" :key="footprint.tool_instance_id" class="head-layout__tool"
        :transform="footprint.tool_instance_id === tool_id ? drag_transform : undefined" tabindex="0" role="button"
        :aria-label="`${name_of(footprint.tool_instance_id)}, U ${position_of(footprint.tool_instance_id)[0]} mm, V ${position_of(footprint.tool_instance_id)[1]} mm. Arrow keys move it by 1 mm, with Shift by 5 mm.`"
        :data-tool="footprint.tool_instance_id" @focus="selected = footprint.tool_instance_id" @keydown="nudge($event, footprint.tool_instance_id)"
        @pointerdown="start_drag('tool', $event, footprint.tool_instance_id)">
        <title>Drag the tool or edit its position below.</title>
        <polygon v-for="(polygon, index) in footprint.polygons_mm" :key="index" :points="points(polygon)" />
      </g>
      <circle v-for="([u, v], index) in handles" :key="index" class="head-layout__handle"
        :cx="u" :cy="-v" r="4" @pointerdown="start_drag(triangle ? 'side' : 'depth', $event)">
        <title>{{ triangle ? 'Drag to scale the triangular plate' : 'Drag to adjust plate depth' }}</title>
      </circle>
    </svg>
    <div class="head-layout__numbers">
      <WizardNumber v-if="rectangle" label="Plate width (mm)" :value="rectangle.width" :min="1" :disabled="disabled"
        @input="plate_dimension('width', $event)" />
      <WizardNumber v-if="rectangle" label="Plate depth (mm)" :value="rectangle.depth" :min="1" :disabled="disabled"
        @input="plate_dimension('depth', $event)" />
      <WizardNumber v-if="triangle" label="Triangle side (mm)" :value="triangle.side" :min="1" :disabled="disabled"
        @input="plate_dimension('side', $event)" />
      <label v-if="tools.length > 1">
        Tool to position
        <select :value="tool_id" class="p-inputtext p-component" :disabled="disabled" @change="select_tool">
          <option v-for="tool in tools" :key="tool.id" :value="tool.id">{{ tool.name }}</option>
        </select>
      </label>
      <WizardNumber v-if="tool_id" :label="`${tool_label} U (mm)`" :value="placement[0]" :disabled="disabled"
        @input="set_position([$event, placement[1]])" />
      <WizardNumber v-if="tool_id" :label="`${tool_label} V (mm)`" :value="placement[1]" :disabled="disabled"
        @input="set_position([placement[0], $event])" />
    </div>
    <table v-if="tools.length > 0" class="head-layout__table" data-testid="placement-table">
      <caption>Tool positions on the plate</caption>
      <thead><tr><th scope="col">Tool</th><th scope="col">U (mm)</th><th scope="col">V (mm)</th></tr></thead>
      <tbody>
        <tr v-for="tool in tools" :key="tool.id" :class="{ 'head-layout__row--selected': tool.id === tool_id }">
          <th scope="row"><button type="button" class="head-layout__pick" :aria-pressed="tool.id === tool_id" @click="selected = tool.id">{{ tool.name }}</button></th>
          <td>{{ position_of(tool.id)[0] }}</td>
          <td>{{ position_of(tool.id)[1] }}</td>
        </tr>
      </tbody>
    </table>
    <p v-if="triangle" class="head-layout__datum">Keep mounts inside the dashed hinge boundary. The dot marks the effector centre.</p>
    <p v-else class="head-layout__datum">The highlighted edge attaches to the carriage. Positive V points away from it.</p>
    <div v-if="head" class="head-layout__auto">
      <Button text size="small" label="Suggest position" :disabled="disabled" @click="emit('arrange', head.head_id)" />
      <Button v-if="proposal" size="small" label="Apply position" :disabled="disabled || !can_apply" @click="emit('accept')" />
    </div>
    <p v-for="position in proposal?.placements" :key="position.tool_instance_id" role="status">
      {{ tools.find(tool => tool.id === position.tool_instance_id)?.name ?? position.tool_instance_id }} proposed at
      U {{ position.position_mm[0] }} mm, V {{ position.position_mm[1] }} mm.
    </p>
    <p v-for="finding in proposal?.findings" :key="finding.finding_id" role="status">{{ finding.message }}</p>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, onBeforeUnmount, ref } from 'vue';

// Ours
import type { DesignLayoutProposal, DesignPlateOutline, HeadDesign } from '@shared-types/generated';
import WizardNumber from '../WizardNumber.vue';

const props = defineProps<{
    head: HeadDesign | undefined; outline: DesignPlateOutline | undefined;
    tools: Array<{id: string; name: string}>; proposal: DesignLayoutProposal | null; disabled: boolean; delta_required: boolean;
    trim?: boolean;
}>();
const emit = defineEmits<{
    plate: [field: 'width' | 'depth' | 'side', value: number];
    style: [triangle: boolean];
    trim: [enabled: boolean];
    placement: [tool: string, position: [number, number]];
    arrange: [head_id: string];
    accept: [];
}>();
const diagram = ref<SVGSVGElement | null>(null);
const selected = ref('');
const active_tool = computed(() => props.tools.find(tool => tool.id === selected.value) ?? props.tools[0]);
const tool_id = computed(() => active_tool.value?.id ?? '');
const tool_label = computed(() => active_tool.value?.name ?? 'Tool');
const rectangle = computed(() => {
    const shape = props.head?.plate.shape;
    return shape !== undefined && typeof shape !== 'string' && 'rectangle' in shape ? shape.rectangle : null;
});
const TRIANGLE_HEIGHT_RATIO = Math.sqrt(3) / 2;
const triangle = computed(() => {
    const shape = props.head?.plate.shape;
    return shape !== undefined && typeof shape !== 'string' && 'delta_triangle' in shape ? shape.delta_triangle : null;
});
const triangle_centre = computed(() => (triangle.value?.side ?? 0) * TRIANGLE_HEIGHT_RATIO / 3);
const can_apply = computed(() => Boolean(props.proposal?.placements.length)
    && !props.proposal?.findings.some(finding => finding.severity === 'error'));
/** Where a tool sits: its stored position, or the plate's default spot while it has none. */
function position_of(id: string): [number, number] {
    return props.head?.placements.find(row => row.tool_instance_id === id)?.position_mm
        ?? [0, triangle.value ? triangle_centre.value : (rectangle.value?.depth ?? 0) / 2];
}
const placement = computed<[number, number]>(() => position_of(tool_id.value));

/** The display name of a tool on the head. */
function name_of(id: string): string {
    return props.tools.find(tool => tool.id === id)?.name ?? id;
}

/** Moves the focused tool with the arrow keys: 1 mm, or 5 mm with Shift. */
function nudge(event: KeyboardEvent, id: string): void {
    const step = event.shiftKey ? 5 : 1;
    const moves: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    const move = moves[event.key];
    if (move === undefined || props.disabled) return;
    event.preventDefault();
    const [u, v] = position_of(id);
    set_position([u + move[0], v + move[1]], id);
}

/** Requests or clears the trimmed plate outline. */
function set_trim(event: Event): void {
    if (event.target instanceof HTMLInputElement) emit('trim', event.target.checked);
}
const view_box = computed(() => {
    const bounds = props.outline?.perimeter_mm ?? [];
    const u = Math.max(50, ...bounds.map(point => Math.abs(point[0])));
    const v = Math.max(50, ...bounds.map(point => point[1]));
    return `${-u - 12} ${-v - 12} ${(u + 12) * 2} ${v + 24}`;
});
const delta = ref<[number, number] | null>(null);
const drag_transform = computed(() => delta.value === null || drag?.kind !== 'tool'
    ? undefined : `translate(${delta.value[0]} ${-delta.value[1]})`);
const plate_polygon = computed<Array<[number, number]>>(() => {
    if (delta.value !== null && drag?.kind === 'side') {
        const [width, height] = resize_triangle(drag.before[1], delta.value[1]);
        return [[-width / 2, 0], [width / 2, 0], [0, height]];
    }
    const shape = rectangle.value;
    if (delta.value === null || drag?.kind !== 'depth' || shape === null) return props.outline?.perimeter_mm ?? [];
    const half = shape.width / 2;
    const depth = Math.max(1, drag.before[1] + delta.value[1]);
    return [[-half, 0], [half, 0], [half, depth], [-half, depth]];
});
const handles = computed(() => (rectangle.value || triangle.value) && !props.disabled ? plate_polygon.value.slice(2) : []);
let drag: { kind: 'tool' | 'depth' | 'side'; tool?: string; pointer: number; anchor: [number, number]; before: [number, number] } | null = null;

/** Derives side and height when the pointer moves the apex. */
function resize_triangle(side: number, offset: number): [number, number] {
    const next = Math.max(1, side + offset / TRIANGLE_HEIGHT_RATIO);
    return [next, next * TRIANGLE_HEIGHT_RATIO];
}

/** Converts model coordinates with V pointing up. */
function points(polygon: Array<[number, number]>): string {
    return polygon.map(([u, v]) => `${u},${-v}`).join(' ');
}

/** Emits a valid plate dimension after the numeric field is committed. */
function plate_dimension(field: 'width' | 'depth' | 'side', value: number): void {
    if (value > 0) emit('plate', field, value);
}

/** Selects the provisional head style. */
function set_style(event: Event): void {
    if (event.target instanceof HTMLInputElement) emit('style', event.target.checked);
}

/** Positions the tool using the numeric fields or a completed drag. */
function set_position(position: [number, number], id = tool_id.value): void {
    if (!props.disabled && id !== '') emit('placement', id, position);
}

/** Makes the same numeric controls available for each tool on the head. */
function select_tool(event: Event): void {
    if (event.target instanceof HTMLSelectElement) selected.value = event.target.value;
}

/** Maps the screen pointer to the schematic's local coordinates. */
function locate(event: PointerEvent): [number, number] | null {
    const matrix = diagram.value?.getScreenCTM();
    if (matrix === null || matrix === undefined) return null;
    const point = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
    return [point.x, -point.y];
}

/** Keeps the pointer interaction local until the user completes the drag. */
function start_drag(kind: 'tool' | 'depth' | 'side', event: PointerEvent, tool?: string): void {
    if (props.disabled || event.button !== 0 || drag !== null) return;
    if (kind === 'depth' && rectangle.value === null) return;
    const anchor = locate(event);
    if (anchor === null) return;
    event.preventDefault();
    if (tool !== undefined) selected.value = tool;
    const before: [number, number] = kind === 'tool'
        ? [...placement.value] : [0, kind === 'side' ? triangle.value?.side ?? 0 : rectangle.value?.depth ?? 0];
    drag = { kind, tool, pointer: event.pointerId, anchor, before };
    window.addEventListener('pointermove', update_drag);
    window.addEventListener('pointerup', finish_drag);
    window.addEventListener('pointercancel', cancel_drag);
}

/** Gives immediate visual feedback without a round trip for each pointer move. */
function update_drag(event: PointerEvent): void {
    if (drag?.pointer !== event.pointerId) return;
    const point = locate(event);
    if (point !== null) delta.value = [point[0] - drag.anchor[0], point[1] - drag.anchor[1]];
}

/** Writes one undoable tool move or plate resize. */
function finish_drag(event: PointerEvent): void {
    if (drag?.pointer !== event.pointerId) return;
    update_drag(event);
    if (delta.value !== null) {
        const new_v = drag.before[1] + delta.value[1];
        if (drag.kind === 'depth') plate_dimension('depth', Math.max(1, new_v));
        else if (drag.kind === 'side') plate_dimension('side', resize_triangle(drag.before[1], delta.value[1])[0]);
        else set_position([drag.before[0] + delta.value[0], new_v], drag.tool);
    }
    cancel_drag();
}

/** Releases the drag listeners and clears its transient picture. */
function cancel_drag(): void {
    drag = null;
    delta.value = null;
    window.removeEventListener('pointermove', update_drag);
    window.removeEventListener('pointerup', finish_drag);
    window.removeEventListener('pointercancel', cancel_drag);
}

onBeforeUnmount(cancel_drag);
</script>

<style scoped>
.head-layout { display: grid; gap: .75rem; min-width: 0; }
.head-layout__drawing { width: 100%; height: 15rem; background: var(--p-content-hover-background); border-radius: .55rem; }
.head-layout__plate { fill: var(--p-content-background); stroke: var(--p-content-border-color); stroke-width: 1.5; }
.head-layout__hinges { fill: none; stroke: var(--p-text-muted-color); stroke-width: 1; stroke-dasharray: 4 3; }
.head-layout__centre { fill: var(--p-text-color); }
.head-layout__mount { stroke: var(--p-primary-color); stroke-width: 2; }
.head-layout__handle { fill: var(--p-primary-color); stroke: var(--p-content-background); stroke-width: 1.5; cursor: ns-resize; touch-action: none; }
.head-layout__tool { fill: color-mix(in srgb, var(--p-primary-color) 45%, transparent); stroke: var(--p-primary-color); stroke-width: .8; cursor: grab; touch-action: none; }
.head-layout__numbers { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: .75rem; }
.head-layout__datum { margin: 0; font-size: .85rem; color: var(--p-text-muted-color); }
.head-layout__table { width: 100%; border-collapse: collapse; font-size: .85rem; }
.head-layout__table caption { text-align: left; color: var(--p-text-muted-color); padding-bottom: .25rem; }
.head-layout__table th, .head-layout__table td { text-align: left; padding: .2rem .35rem; border-bottom: 1px solid var(--p-content-border-color); }
.head-layout__row--selected { background: var(--p-content-hover-background); }
.head-layout__pick { background: none; border: 0; padding: 0; font: inherit; color: var(--p-primary-color); cursor: pointer; text-decoration: underline; }
.head-layout__tool:focus-visible { outline: 2px solid var(--p-primary-color); outline-offset: 1px; }
.head-layout__auto { display: flex; flex-wrap: wrap; gap: .35rem; }
</style>
