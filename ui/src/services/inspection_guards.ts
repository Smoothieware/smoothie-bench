// Ours
import type {
    InspectionClassification, InspectionSection, PartTracePage, PartTraceRecord,
} from '@shared-types/generated';
import { is_array_of, is_record, is_vec3 } from './guards';

const AXES = ['x', 'y', 'z'];
const STATES = ['rapid', 'cutting', 'extruding', 'laser_on', 'probing', 'other'];
/** Largest section the server sends (1024 × 1024 settled). */
const MAX_SECTION_PIXELS = 1024 * 1024;

function is_count(value: unknown): value is number {
    return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

function is_decimal(value: unknown): value is string {
    return typeof value === 'string' && /^\d{1,20}$/.test(value);
}

/** Bytes of a base64 string, checked against the expected count before decoding. */
export function decode_material_ids(section: InspectionSection): Uint8Array | null {
    const expected = section.width * section.height;
    const text = section.material_ids_b64;
    const padding = text.endsWith('==') ? 2 : text.endsWith('=') ? 1 : 0;
    if (text.length % 4 !== 0 || (text.length / 4) * 3 - padding !== expected) return null;
    try {
        const binary = atob(text);
        const out = new Uint8Array(binary.length);
        for (let i = 0; i < binary.length; i += 1) out[i] = binary.charCodeAt(i);
        return out.length === expected ? out : null;
    } catch {
        return null;
    }
}

/** Answer of `GET .../inspection/section`. */
export function is_inspection_section(value: unknown): value is InspectionSection {
    if (!is_record(value)) return false;
    const v = value;
    return typeof v.piece_id === 'string' && is_count(v.generation) && is_count(v.epoch) && is_count(v.version)
        && typeof v.axis === 'string' && AXES.includes(v.axis)
        && (v.source === 'current' || v.source === 'baseline') && (v.quality === 'preview' || v.quality === 'settled')
        && typeof v.exact === 'boolean' && typeof v.empty === 'boolean'
        && typeof v.coordinate_mm === 'number' && Number.isFinite(v.coordinate_mm)
        && is_decimal(v.reset_op) && is_decimal(v.cutoff_op)
        && [v.u_axis, v.v_axis, v.first_center_mm, v.step_u_mm, v.step_v_mm, v.bounds_min_mm, v.bounds_max_mm].every(is_vec3)
        && typeof v.spacing_mm === 'number' && v.spacing_mm > 0 && is_count(v.stride) && (v.stride as number) >= 1
        && is_count(v.width) && is_count(v.height) && (v.width as number) * (v.height as number) <= MAX_SECTION_PIXELS
        && typeof v.material_ids_b64 === 'string';
}

/** Answer of `POST .../inspection/classification`. */
export function is_inspection_classification(value: unknown): value is InspectionClassification {
    return is_record(value) && typeof value.piece_id === 'string' && is_count(value.generation) && is_count(value.epoch)
        && is_count(value.serial) && is_count(value.revision)
        && is_array_of(value.classes, (item: unknown): item is [number, number] =>
            Array.isArray(item) && item.length === 2 && item.every(is_count));
}

function is_trace_record(value: unknown): value is PartTraceRecord {
    return is_record(value) && is_count(value.sequence) && is_count(value.segment_id) && is_count(value.t0_us)
        && is_count(value.t1_us) && (value.t1_us as number) >= (value.t0_us as number)
        && is_vec3(value.from_mm) && is_vec3(value.to_mm)
        && typeof value.category === 'string' && STATES.includes(value.category) && typeof value.dwell === 'boolean';
}

/** Answer of `GET .../inspection/trace`. */
export function is_part_trace_page(value: unknown): value is PartTracePage {
    return is_record(value) && is_count(value.generation) && is_count(value.trace_epoch)
        && is_count(value.oldest_sequence) && is_count(value.next_sequence) && typeof value.gap === 'boolean'
        && (value.partial_reason === null || value.partial_reason === 'expired' || value.partial_reason === 'restored')
        && is_array_of(value.records, is_trace_record) && is_count(value.elapsed_us)
        && typeof value.total_tip_mm === 'number' && Number.isFinite(value.total_tip_mm);
}
