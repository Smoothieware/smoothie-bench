// External
import type { MaterialCategory, MaterialEntry, MaterialView, ToolDefinition, ToolKind } from '@shared-types/generated';

/** One input of a library form. `pair` is a low and a high number. */
export interface FormField {
    key: string;
    label: string;
    input: 'text' | 'number' | 'optional_number' | 'flag' | 'color' | 'choice' | 'pair' | 'laser';
    unit?: string;
    options?: Record<string, { label: string }>;
}

const TOOL_KIND_LABELS: Record<ToolKind, string> = {
    turning: 'Lathe tool', endmill: 'Flat end mill', ball_endmill: 'Ball end mill', bullnose_endmill: 'Bull-nose end mill', drill: 'Drill', v_bit: 'V-bit',
    engraver: 'Engraver', face_mill: 'Face mill', extruder: 'FDM nozzle', laser: 'Laser', pen: 'Pen', vacuum: 'Vacuum nozzle',
    gripper: 'Gripper', probe_tip: 'Probe tip', camera: 'Camera',
};

const MATERIAL_CATEGORIES: Record<MaterialCategory, string> = {
    metal: 'Metal', plastic: 'Plastic', wood: 'Wood', foam: 'Foam', wax: 'Wax', composite: 'Composite', paper: 'Paper', other: 'Other',
};

/** Turns a label table into select options. */
function options(labels: Record<string, string>): Record<string, { label: string }> {
    return Object.fromEntries(Object.entries(labels).map(([value, label]) => [value, { label }]));
}

/** A number field. */
function number(key: string, label: string, unit = 'mm'): FormField {
    return { key, label, unit, input: 'number' };
}

/** A number that may be left empty. */
function optional(key: string, label: string, unit = 'mm'): FormField {
    return { key, label, unit, input: 'optional_number' };
}

const CUTTING: FormField[] = [
    number('flute_length_mm', 'Flute length'), number('flutes', 'Flutes', ''), optional('max_rpm', 'Highest speed', 'rpm'),
    optional('plunge_feed_limit_mm_min', 'Highest plunge feed', 'mm/min'), optional('holder_diameter_mm', 'Holder diameter'),
    optional('holder_length_mm', 'Holder length'),
    optional('life_mm3', 'Tool life, aluminium removed', 'mm³'), number('worn_radius_loss_mm', 'Radius lost when worn out'), number('used_mm3', 'Life already used', 'mm³'),
    { key: 'center_cutting', label: 'Cuts when plunging', input: 'flag' },
];

/** Which fields each kind of tool has beyond the common ones. */
const TOOL_KIND_FIELDS: Record<ToolKind, FormField[]> = {
    turning: CUTTING, endmill: CUTTING, ball_endmill: CUTTING, bullnose_endmill: [number('corner_radius_mm', 'Corner radius'), ...CUTTING],
    drill: [optional('tip_angle_deg', 'Point angle', '°'), ...CUTTING],
    v_bit: [optional('tip_angle_deg', 'Included angle', '°'), number('tip_flat_mm', 'Flat at the tip'), ...CUTTING],
    engraver: [optional('tip_angle_deg', 'Included angle', '°'), number('tip_flat_mm', 'Flat at the tip'), ...CUTTING],
    face_mill: CUTTING, extruder: [], laser: [], pen: [], vacuum: [], gripper: [], probe_tip: [], camera: [],
};

/** The form of a tool of one kind. */
export function tool_fields(kind: ToolKind): FormField[] {
    return [
        { key: 'id', label: 'Id', input: 'text' }, { key: 'description', label: 'Description', input: 'text' },
        { key: 'kind', label: 'Kind', input: 'choice', options: options(TOOL_KIND_LABELS) },
        number('diameter_mm', kind === 'extruder' ? 'Nozzle diameter' : kind === 'pen' ? 'Line width' : 'Diameter'),
        number('length_mm', 'Overall length'), optional('shank_diameter_mm', 'Shank diameter'), ...TOOL_KIND_FIELDS[kind],
    ];
}

export const MATERIAL_FIELDS: FormField[] = [
    { key: 'name', label: 'Name (lowercase, digits, _)', input: 'text' },
    { key: 'category', label: 'Category', input: 'choice', options: options(MATERIAL_CATEGORIES) },
    number('density_g_cm3', 'Density', 'g/cm³'), { key: 'color_srgb', label: 'Colour', input: 'color' },
    { key: 'conductive', label: 'A conductive probe triggers on it', input: 'flag' },
    optional('max_chip_load_mm_per_tooth', 'Highest chip load per tooth'),
    { key: 'surface_speed_m_min', label: 'Surface speed range', input: 'pair', unit: 'm/min' },
    optional('min_extrude_temp_c', 'Lowest extrusion temperature', '°C'),
    { key: 'recommended_temp_c', label: 'Printing temperature range', input: 'pair', unit: '°C' },
    optional('bed_temp_min_c', 'Lowest bed temperature', '°C'),
    { key: 'laser', label: 'Own laser response (empty: by category)', input: 'laser' },
];

/** The members of a material's own laser response, in the order the form shows them. */
export const LASER_MEMBERS = [
    { key: 'absorptance', label: 'Share absorbed' }, { key: 'mark_threshold_j_mm2', label: 'Marks from, J/mm²' },
    { key: 'cut_threshold_j_mm2', label: 'Removes from, J/mm²' }, { key: 'specific_energy_j_mm3', label: 'Energy per mm³, J' },
    { key: 'kerf_factor', label: 'Cut width, × spot diameter' },
] as const;

/** A new tool with usable numbers. */
export function new_tool(): ToolDefinition {
    return {
        id: '', kind: 'endmill', description: '', diameter_mm: 3, flute_length_mm: 12, length_mm: 40, shank_diameter_mm: null, flutes: 2,
        corner_radius_mm: 0, tip_angle_deg: null, tip_flat_mm: 0, center_cutting: true, max_rpm: null, chip_load_mm_per_tooth: null,
        spindle_direction: null, plunge_feed_limit_mm_min: null, holder_diameter_mm: null, holder_length_mm: null,
        color_srgb: null, ink_capacity_mm2: null, life_mm3: null, worn_radius_loss_mm: 0, used_mm3: 0,
    };
}

/** The stored form of a listed material; a new one when there is none. */
export function material_entry(view: MaterialView | null): MaterialEntry {
    return {
        name: view?.name ?? '', category: view?.category ?? 'other', density_g_cm3: view?.density_g_cm3 ?? 1,
        color_srgb: view?.color_srgb ?? [128, 128, 128], conductive: view?.is_conductive ?? false,
        max_chip_load_mm_per_tooth: view?.machinability?.max_chip_load_mm_per_tooth ?? null,
        surface_speed_m_min: view?.machinability?.recommended_surface_speed_m_min ?? null,
        min_extrude_temp_c: view?.print?.min_extrude_temp_c ?? null, recommended_temp_c: view?.print?.recommended_temp_c ?? null,
        bed_temp_min_c: view?.print?.bed_temp_min_c ?? null, laser: view?.laser ?? null, deleted: false,
    };
}

/** `#rrggbb` of a colour. */
export function to_hex(color: readonly number[]): string {
    return `#${color.map(part => part.toString(16).padStart(2, '0')).join('')}`;
}

/** The colour of `#rrggbb`. */
export function from_hex(text: string): [number, number, number] {
    return [1, 3, 5].map(at => Number.parseInt(text.slice(at, at + 2), 16) || 0) as [number, number, number];
}

/** The outline of a rotating tool seen from the side, tip down at y = 0, as SVG polygon points in mm. */
export function tool_outline(tool: ToolDefinition): string {
    const radius = tool.diameter_mm / 2;
    const top = Math.max(tool.length_mm, radius);
    let tip: [number, number][] = [[-radius, 0], [radius, 0]];
    if (tool.kind === 'ball_endmill' || tool.kind === 'bullnose_endmill') {
        const corner = tool.kind === 'ball_endmill' ? radius : Math.min(tool.corner_radius_mm, radius);
        const arc = (from: number, centre: number): [number, number][] => [0, 1, 2, 3, 4, 5, 6].map(step => {
            const angle = from + step * Math.PI / 12;
            return [centre + corner * Math.cos(angle), corner + corner * Math.sin(angle)];
        });
        tip = [...arc(Math.PI, -radius + corner), ...arc(1.5 * Math.PI, radius - corner)];
    } else if (tool.tip_angle_deg !== null && tool.tip_angle_deg > 0 && tool.tip_angle_deg < 180) {
        const flat = Math.min(tool.tip_flat_mm / 2, radius);
        const height = (radius - flat) / Math.tan(tool.tip_angle_deg * Math.PI / 360);
        tip = [[-radius, height], [-flat, 0], [flat, 0], [radius, height]];
    }
    return [[-radius, top] as [number, number], ...tip, [radius, top] as [number, number]]
        .map(([x, y]) => `${x.toFixed(3)},${(top - y).toFixed(3)}`).join(' ');
}
