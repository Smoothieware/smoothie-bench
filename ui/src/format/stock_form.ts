// Ours
import type { StockShape, WorkpieceCreate } from '@shared-types/generated';

/** Smallest accepted pitch, mm (spec 06 6.14.1). */
export const MIN_PITCH_MM = 0.01;

/** Largest accepted pitch, mm. */
export const MAX_PITCH_MM = 1.0;

/** Default pitch, mm (settings `workpiece.default_pitch_mm`). */
export const DEFAULT_PITCH_MM = 0.1;

/** Milliseconds the dialog form must stay unchanged before the memory estimate is requested. */
export const ESTIMATE_DEBOUNCE_MS = 400;

/** Default material id. */
export const DEFAULT_MATERIAL = 'aluminium_6061';

/** Materials offered in the dialog (the field also accepts any other id from the server's material table). */
export const MATERIAL_OPTIONS: readonly string[] = [
    'aluminium_6061', 'steel_1018', 'brass_360', 'wood_pine', 'pla', 'abs',
];

/** Shape kinds the dialog offers. */
export type StockKind = StockShape['kind'];

/** Pitch presets of the stock dialog (plan 12 AR-23), mm. */
export const PITCH_PRESETS: readonly { label: string; pitch_mm: number }[] = [
    { label: 'Draft', pitch_mm: 0.5 },
    { label: 'Normal', pitch_mm: 0.1 },
    { label: 'Fine', pitch_mm: 0.05 },
    { label: 'Ultra', pitch_mm: 0.02 },
];

/** Resolution mode of a new workpiece: the session default, or an override. */
export type StockMode = 'inherit' | 'optimized' | 'full';

/** Mode choices of the stock dialog. */
export const MODE_OPTIONS: readonly { label: string; value: StockMode }[] = [
    { label: 'Session default', value: 'inherit' },
    { label: 'Optimized', value: 'optimized' },
    { label: 'Full', value: 'full' },
];

/** Editable state of the stock dialog (numbers are `null` while an input is empty). */
export interface StockForm {
    /** Workpiece id. */
    id: string;
    /** Display name. */
    name: string;
    /** Shape kind. */
    kind: StockKind;
    /** Box or empty lattice size X, Y, Z, mm. */
    size_mm: (number | null)[];
    /** Cylinder diameter, mm. */
    diameter_mm: number | null;
    /** Tube inner diameter, mm. */
    inner_diameter_mm: number | null;
    /** Extrusion outline, one `x y` point per line, mm. */
    outline: string;
    /** Turn about X, Y, Z, degrees. */
    rotation_deg: (number | null)[];
    /** Cylinder length, mm (also the length of a tube). */
    length_mm: number | null;
    /** Cylinder axis. */
    axis: string;
    /** Stock minimum corner in the part frame, mm. */
    origin_mm: (number | null)[];
    /** File of mesh or saved-workpiece stock (never remembered: browsers do not keep file access). */
    stock_file: File | null;
    /** Material id. */
    material: string;
    /** Pitch, mm. */
    pitch_mm: number | null;
    /** Resolution mode override. */
    resolution_mode: StockMode;
}

/** Outcome of validating a form: the request, or one message per invalid field. */
export interface FormValidation {
    /** True when `create` is usable. */
    is_valid: boolean;
    /** The request to send (null while invalid). */
    create: WorkpieceCreate | null;
    /** Messages by field name (`id`, `size`, `file`, `inner`, `outline`, `rotation`, `diameter`, `length`, `axis`, `origin`, `material`, `pitch`). */
    errors: Record<string, string>;
}

/** A form with the defaults of a 100 x 100 x 20 mm aluminium block at the part-frame origin. */
export function default_form(): StockForm {
    return {
        id: 'wp_main', name: 'Stock', kind: 'box', size_mm: [100, 100, 20], diameter_mm: 50, length_mm: 50, axis: 'z',
        inner_diameter_mm: 40, outline: '0 0\n60 0\n60 20\n20 20\n20 40\n0 40', rotation_deg: [0, 0, 0],
        stock_file: null, origin_mm: [0, 0, 0], material: DEFAULT_MATERIAL, pitch_mm: DEFAULT_PITCH_MM, resolution_mode: 'inherit',
    };
}

/** True for a finite number. */
function is_finite_number(value: number | null | undefined): value is number {
    return typeof value === 'number' && Number.isFinite(value);
}

/** True for a finite, strictly positive number. */
function is_positive(value: number | null | undefined): value is number {
    return is_finite_number(value) && value > 0;
}

/** Reads three numbers from an editable list; null when one is missing. */
function vec3(values: readonly (number | null)[]): [number, number, number] | null {
    const [x, y, z] = values;
    return is_finite_number(x) && is_finite_number(y) && is_finite_number(z) ? [x, y, z] : null;
}

/** Finest pitch the slider reaches, mm (finer ones are typed). */
export const SLIDER_MIN_PITCH_MM = 0.02;

/** Slider position (0 to 100, logarithmic) of a pitch. */
export function pitch_to_slider(pitch_mm: number): number {
    const ratio = Math.log(pitch_mm / SLIDER_MIN_PITCH_MM) / Math.log(MAX_PITCH_MM / SLIDER_MIN_PITCH_MM);
    return Math.round(Math.min(1, Math.max(0, ratio)) * 100);
}

/** Pitch of a slider position, rounded to a micrometre. */
export function slider_to_pitch(position: number): number {
    const pitch = SLIDER_MIN_PITCH_MM * (MAX_PITCH_MM / SLIDER_MIN_PITCH_MM) ** (position / 100);
    return Math.round(pitch * 1000) / 1000;
}

/** The form that produces a request, so a remembered stock can be edited again. */
export function form_from_create(create: WorkpieceCreate): StockForm {
    const form = default_form();
    const shape = create.shape;
    if (shape.kind === 'cylinder') {
        Object.assign(form, { diameter_mm: shape.diameter_mm, length_mm: shape.length_mm, axis: shape.axis });
    } else if (shape.kind === 'tube') {
        Object.assign(form, {
            diameter_mm: shape.outer_diameter_mm, inner_diameter_mm: shape.inner_diameter_mm,
            length_mm: shape.length_mm, axis: shape.axis,
        });
    } else if (shape.kind === 'extrusion') {
        form.outline = shape.points_mm.map(point => point.join(' ')).join('\n');
        form.length_mm = shape.height_mm;
    } else {
        form.size_mm = [...shape.size_mm];
    }
    const mode = MODE_OPTIONS.find(option => option.value === create.resolution_mode)?.value ?? 'inherit';
    return {
        ...form, id: create.id, name: create.name, kind: shape.kind, origin_mm: [...create.origin_in_machine_mm],
        // A stock remembered before rotation existed has none.
        rotation_deg: Array.isArray(create.rotation_deg) ? [...create.rotation_deg] : [0, 0, 0],
        material: create.material, pitch_mm: create.pitch_mm, resolution_mode: mode,
    };
}

/** Reads an outline of one `x y` point per line (commas allowed); null unless it holds three or more points. */
export function parse_outline(text: string): [number, number][] | null {
    const points: [number, number][] = [];
    for (const line of text.split('\n').map(part => part.trim()).filter(part => part.length > 0)) {
        const [x, y, ...rest] = line.split(/[\s,;]+/).map(Number);
        if (x === undefined || y === undefined || rest.length > 0 || !Number.isFinite(x) || !Number.isFinite(y)) {
            return null;
        }
        points.push([x, y]);
    }
    return points.length >= 3 ? points : null;
}

/** The box a stock request will fill in the part frame, mm: its minimum corner is the origin. Null when only
 * the server knows the size (uploaded files). Turned stock uses the box around the turned box, as the server does. */
export function stock_box(create: WorkpieceCreate): { origin_mm: [number, number, number]; size_mm: [number, number, number] } | null {
    const shape = create.shape;
    if (shape.kind === 'import_mesh' || shape.kind === 'from_sbwp') return null;
    let size: [number, number, number];
    if (shape.kind === 'cylinder' || shape.kind === 'tube') {
        const diameter = shape.kind === 'cylinder' ? shape.diameter_mm : shape.outer_diameter_mm;
        size = [diameter, diameter, diameter];
        size[shape.axis === 'x' ? 0 : shape.axis === 'y' ? 1 : 2] = shape.length_mm;
    } else if (shape.kind === 'extrusion') {
        const span = (k: 0 | 1): number => Math.max(...shape.points_mm.map(p => p[k])) - Math.min(...shape.points_mm.map(p => p[k]));
        size = [span(0), span(1), shape.height_mm];
    } else {
        size = shape.size_mm;
    }
    const columns = [[size[0], 0, 0], [0, size[1], 0], [0, 0, size[2]]];
    create.rotation_deg.forEach((degrees, axis) => {
        const angle = degrees * Math.PI / 180;
        const u = (axis + 1) % 3;
        const v = (axis + 2) % 3;
        for (const column of columns) {
            const a = column[u] ?? 0;
            const b = column[v] ?? 0;
            column[u] = Math.cos(angle) * a - Math.sin(angle) * b;
            column[v] = Math.sin(angle) * a + Math.cos(angle) * b;
        }
    });
    const around = (k: number): number => columns.reduce((sum, column) => sum + Math.abs(column[k] ?? 0), 0);
    return { origin_mm: create.origin_in_machine_mm, size_mm: [around(0), around(1), around(2)] };
}

/** True for the kinds a rotation applies to. */
export function can_turn(kind: StockKind): boolean {
    return kind !== 'empty' && kind !== 'from_sbwp';
}

/** True for the stock kinds made from an uploaded file. */
export function is_file_kind(kind: StockKind): kind is 'import_mesh' | 'from_sbwp' {
    return kind === 'import_mesh' || kind === 'from_sbwp';
}

/** Builds the shape of a form when its fields are valid, else records the errors. */
function build_shape(form: StockForm, errors: Record<string, string>): StockShape | null {
    if (form.kind === 'cylinder') {
        if (!is_positive(form.diameter_mm)) {
            errors.diameter = 'The diameter must be a positive number.';
        }
        if (!is_positive(form.length_mm)) {
            errors.length = 'The length must be a positive number.';
        }
        if (!['x', 'y', 'z'].includes(form.axis)) {
            errors.axis = 'The axis must be x, y or z.';
        }
        return is_positive(form.diameter_mm) && is_positive(form.length_mm) && errors.axis === undefined
            ? { kind: 'cylinder', diameter_mm: form.diameter_mm, length_mm: form.length_mm, axis: form.axis }
            : null;
    }
    if (form.kind === 'extrusion') {
        const points = parse_outline(form.outline);
        if (points === null) {
            errors.outline = 'Give at least three points, one "x y" pair per line.';
        }
        if (!is_positive(form.length_mm)) {
            errors.length = 'The height must be a positive number.';
        }
        return points !== null && is_positive(form.length_mm)
            ? { kind: 'extrusion', points_mm: points, height_mm: form.length_mm }
            : null;
    }
    if (form.kind === 'tube') {
        const { diameter_mm: outer, inner_diameter_mm: inner, length_mm: length, axis } = form;
        if (!is_positive(outer)) {
            errors.diameter = 'The diameter must be a positive number.';
        }
        if (!is_positive(inner) || (is_positive(outer) && inner >= outer)) {
            errors.inner = 'The inner diameter must be positive and smaller than the outer one.';
        }
        if (!is_positive(length)) {
            errors.length = 'The length must be a positive number.';
        }
        return is_positive(outer) && is_positive(inner) && inner < outer && is_positive(length)
            ? { kind: 'tube', outer_diameter_mm: outer, inner_diameter_mm: inner, length_mm: length, axis }
            : null;
    }
    if (is_file_kind(form.kind)) {
        if (form.stock_file === null) {
            errors.file = form.kind === 'import_mesh'
                ? 'Choose an STL or OBJ file of a closed mesh.'
                : 'Choose a saved workpiece (.sbwp).';
            return null;
        }
        // The server reads the file and fills both fields.
        return { kind: form.kind, file: '', size_mm: [0, 0, 0] };
    }
    const size = vec3(form.size_mm);
    if (size === null || !size.every(is_positive)) {
        errors.size = 'Every dimension must be a positive number.';
        return null;
    }
    return { kind: form.kind, size_mm: size };
}

/** Validates the dialog the same way the server does (`WorkpieceCreate::check`) and builds the request. */
export function validate_form(edited: StockForm): FormValidation {
    // A saved workpiece brings material and pitch, and their hidden fields must not block it.
    const form = edited.kind === 'from_sbwp'
        ? { ...edited, material: DEFAULT_MATERIAL, pitch_mm: DEFAULT_PITCH_MM }
        : edited;
    const errors: Record<string, string> = {};
    if (form.id.length === 0 || !/^[A-Za-z0-9_-]+$/.test(form.id)) {
        errors.id = 'The id must be letters, digits, "_" or "-".';
    }
    if (form.material.trim().length === 0) {
        errors.material = 'Choose a material.';
    }
    if (!is_finite_number(form.pitch_mm) || form.pitch_mm < MIN_PITCH_MM || form.pitch_mm > MAX_PITCH_MM) {
        errors.pitch = `The pitch must be between ${MIN_PITCH_MM} and ${MAX_PITCH_MM} mm.`;
    }
    const origin = vec3(form.origin_mm);
    if (origin === null) {
        errors.origin = 'The origin needs three numbers.';
    }
    const rotation = can_turn(form.kind) ? vec3(form.rotation_deg) : [0, 0, 0] as [number, number, number];
    if (rotation === null) {
        errors.rotation = 'The rotation needs three numbers.';
    }
    const shape = build_shape(form, errors);
    if (Object.keys(errors).length > 0 || shape === null || origin === null || rotation === null || !is_finite_number(form.pitch_mm)) {
        return { is_valid: false, create: null, errors };
    }
    return {
        is_valid: true,
        errors,
        create: {
            id: form.id,
            name: form.name.trim().length > 0 ? form.name.trim() : form.id,
            shape,
            origin_in_machine_mm: origin,
            material: form.material.trim(),
            pitch_mm: form.pitch_mm,
            resolution_mode: form.resolution_mode,
            rotation_deg: rotation,
        },
    };
}

/** Readable bytes (`12.3 MiB`). */
export function format_bytes(bytes: number): string {
    const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
    let value = Math.max(0, bytes);
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
        value /= 1024;
        unit += 1;
    }
    return `${unit === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

/** Readable volume: cm³ from 1000 mm³, else mm³. */
export function format_volume(mm3: number): string {
    return Math.abs(mm3) >= 1000 ? `${(mm3 / 1000).toFixed(2)} cm³` : `${mm3.toFixed(1)} mm³`;
}
