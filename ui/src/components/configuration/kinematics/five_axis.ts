// Ours
import type { FiveAxisArrangement } from '@shared-types/generated';

/** The three machine layouts. */
export type ArrangementKind = 'table_table' | 'head_head' | 'head_table';

export const ARRANGEMENT_LABELS: Record<ArrangementKind, { label: string }> = {
    table_table: { label: 'Table-table (trunnion)' },
    head_head: { label: 'Head-head (swivel head)' },
    head_table: { label: 'Head-table' },
};

/** The names of the two axis members of each layout, with what they do. */
export const ARRANGEMENT_AXES: Record<ArrangementKind, readonly [member: string, label: string][]> = {
    table_table: [['tilt_axis', 'Tilting table axis'], ['rotate_axis', 'Rotating table axis']],
    head_head: [['first_axis', 'Axis nearer the frame'], ['second_axis', 'Axis nearer the tool']],
    head_table: [['head_axis', 'Head axis'], ['table_axis', 'Table axis']],
};

/** Layout and axes of a stored arrangement. */
export function read_arrangement(value: FiveAxisArrangement): { kind: ArrangementKind; axes: [string, string] } {
    if ('table_table' in value) return { kind: 'table_table', axes: [value.table_table.tilt_axis, value.table_table.rotate_axis] };
    if ('head_head' in value) return { kind: 'head_head', axes: [value.head_head.first_axis, value.head_head.second_axis] };
    return { kind: 'head_table', axes: [value.head_table.head_axis, value.head_table.table_axis] };
}

/** An arrangement of a layout with two axes. */
export function make_arrangement(kind: ArrangementKind, [first, second]: [string, string]): FiveAxisArrangement {
    if (kind === 'table_table') return { table_table: { tilt_axis: first, rotate_axis: second } };
    if (kind === 'head_head') return { head_head: { first_axis: first, second_axis: second } };
    return { head_table: { head_axis: first, table_axis: second } };
}
