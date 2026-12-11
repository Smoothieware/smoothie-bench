// Ours
import type { AxisView, PeripheralView } from '@shared-types/generated';

/** Text for a missing value. */
export const MISSING = '—';

/** A length in mm with three decimals (`12.500`), or `—`. */
export function format_mm(value: number | null | undefined): string {
    return value === null || value === undefined || !Number.isFinite(value) ? MISSING : value.toFixed(3);
}

/** One line per axis, e.g. `X 12.500  Y 0.000  Z -5.000`. */
export function format_axis_positions(axes: readonly AxisView[]): string {
    return axes.map(axis => `${axis.axis_id.toUpperCase()} ${format_mm(axis.position)}`).join('  ');
}

/** A tool tip position `X 1.000 Y 2.000 Z 3.000`. */
export function format_point(point: readonly number[] | null | undefined): string {
    if (point === null || point === undefined || point.length < 3) {
        return MISSING;
    }
    return ['X', 'Y', 'Z'].map((label, index) => `${label} ${format_mm(point[index])}`).join(' ');
}

/** A spindle speed `12 000 rpm` (space grouping, no decimals; locale-independent). */
export function format_rpm(value: number | null | undefined): string {
    if (value === null || value === undefined || !Number.isFinite(value)) {
        return MISSING;
    }
    const rounded = Math.round(value);
    const grouped = String(Math.abs(rounded)).replace(/\B(?=(\d{3})+(?!\d))/g, ' ');
    return `${rounded < 0 ? '-' : ''}${grouped} rpm`;
}

/** A temperature `215.0 °C`. */
export function format_temperature(value: number | null | undefined): string {
    return value === null || value === undefined || !Number.isFinite(value) ? MISSING : `${value.toFixed(1)} °C`;
}

/** Simulated time `HH:mm:ss.mmm` from microseconds. */
export function format_sim_time(us: number | null | undefined): string {
    if (us === null || us === undefined || !Number.isFinite(us) || us < 0) {
        return MISSING;
    }
    const total_ms = Math.floor(us / 1000);
    const ms = total_ms % 1000;
    const total_s = Math.floor(total_ms / 1000);
    const pad = (n: number, width = 2): string => String(n).padStart(width, '0');
    return `${pad(Math.floor(total_s / 3600))}:${pad(Math.floor(total_s / 60) % 60)}:${pad(total_s % 60)}.${pad(ms, 3)}`;
}

/** Local wall-clock time in the bench's year-month-day display format. */
export function format_wall_time(ms: number): string {
    const time = new Date(ms);
    if (!Number.isFinite(time.getTime())) return MISSING;
    const pad = (value: number): string => String(value).padStart(2, '0');
    return `${time.getFullYear()}-${pad(time.getMonth() + 1)}-${pad(time.getDate())} ${pad(time.getHours())}:${pad(time.getMinutes())}:${pad(time.getSeconds())}`;
}

/** The readable label of a session state (`waiting_for_board` → `waiting for board`). */
export function format_state(state: string | null | undefined): string {
    return state === null || state === undefined || state === '' ? MISSING : state.replace(/_/g, ' ');
}

/** Spindle peripherals of a snapshot (value is the actual rpm). */
export function spindles(peripherals: readonly PeripheralView[]): PeripheralView[] {
    return peripherals.filter(p => p.kind === 'spindle');
}

/** Heater peripherals of a snapshot (value is the temperature in °C). */
export function heaters(peripherals: readonly PeripheralView[]): PeripheralView[] {
    return peripherals.filter(p => p.kind === 'heater');
}
