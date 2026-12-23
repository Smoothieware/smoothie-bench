/**
 * The fields of a `?` reply, as written by `Robot::print_position` (third_party/SmoothieV2/Firmware/src/robot/Robot.cpp):
 * `F` is requested rate and override when idle, with the current rate first while moving; `S` is spindle speed or laser
 * S value; `L` is the present laser power; `SD` is the seconds played and the percent done; temperatures appear only
 * outside grbl mode, one `name:current,target` field per controller.
 */
export interface StatusReport {
    /** State word as the firmware wrote it. */
    state: string;
    /** Position in the active work coordinate system, mm. */
    work_mm: number[] | null;
    /** Machine position, mm. */
    machine_mm: number[] | null;
    /** Rate the machine moves at now, mm/min; null when it stands. */
    current_feed: number | null;
    /** Programmed rate, mm/min. */
    requested_feed: number | null;
    /** Speed override, percent. */
    override_percent: number | null;
    /** The S value. */
    s_value: number | null;
    /** Present laser power, when a laser reports it. */
    laser_power: number | null;
    /** Temperature controllers. */
    temperatures: { name: string; current_c: number; target_c: number }[];
    /** The file being played. */
    job: { elapsed_s: number; percent: number } | null;
}

/** Numbers of a comma-separated field. */
function numbers(text: string): number[] {
    return parse_axis_vector(text) ?? [];
}

/** An axis vector, or null when any entry is empty or not finite, so a later axis never shifts into an earlier column. */
export function parse_axis_vector(text: string): number[] | null {
    const tokens = text.split(',').map(token => token.trim());
    if (tokens.some(token => token === '' || !Number.isFinite(Number(token)))) return null;
    return tokens.map(Number);
}

/**
 * The entries of the `F` field, or null unless there are exactly two (requested, override) or three (current,
 * requested, override) non-empty finite numbers. `Number('')` is 0, so empty tokens are rejected explicitly: a
 * malformed `600,,85` must never be read as an idle report or confirm a pending feed change.
 */
export function parse_feed_field(text: string): number[] | null {
    const tokens = text.split(',').map(token => token.trim());
    if (tokens.length < 2 || tokens.length > 3) return null;
    if (tokens.some(token => token === '')) return null;
    const values = tokens.map(Number);
    return values.every(value => Number.isFinite(value)) ? values : null;
}

/** Parses one status reply, or null for any other text. */
export function parse_report(text: string): StatusReport | null {
    const found = /<([A-Za-z]+)\|([^>]*)>/.exec(text);
    if (found === null) return null;
    const report: StatusReport = {
        state: found[1] ?? '', work_mm: null, machine_mm: null, current_feed: null, requested_feed: null,
        override_percent: null, s_value: null, laser_power: null, temperatures: [], job: null,
    };
    for (const field of (found[2] ?? '').split('|')) {
        const colon = field.indexOf(':');
        if (colon < 0) continue;
        const name = field.slice(0, colon);
        const values = numbers(field.slice(colon + 1));
        const [first = null, second = null] = values;
        if (name === 'MPos') report.machine_mm = parse_axis_vector(field.slice(colon + 1));
        else if (name === 'WPos') report.work_mm = parse_axis_vector(field.slice(colon + 1));
        else if (name === 'F') {
            const feed = parse_feed_field(field.slice(colon + 1));
            if (feed === null) continue;
            const is_moving = feed.length > 2;
            report.current_feed = is_moving ? feed[0] ?? null : null;
            report.requested_feed = is_moving ? feed[1] ?? null : feed[0] ?? null;
            report.override_percent = is_moving ? feed[2] ?? null : feed[1] ?? null;
        } else if (name === 'S') report.s_value = first;
        else if (name === 'L') report.laser_power = first;
        else if (name === 'SD') report.job = first === null || second === null ? null : { elapsed_s: first, percent: second };
        else if (first !== null && second !== null) report.temperatures.push({ name, current_c: first, target_c: second });
    }
    return report;
}

/** One decoder per connection. Never join a partial frame across reconnects. */
export class BoardFrames {
    private tail = '';

    public take(chunk: string): string[] {
        const input = this.tail + chunk;
        this.tail = '';
        const frames: string[] = [];
        let start = 0;
        for (const match of input.matchAll(/<[^<>]*>|<[^<>]*$/g)) {
            const prefix = input.slice(start, match.index);
            if (prefix.trim()) frames.push(prefix);
            const frame = match[0];
            if (frame.endsWith('>')) frames.push(frame);
            else if (frame.length <= 8192) this.tail = frame;
            start = match.index! + frame.length;
        }
        if (input.slice(start).trim()) frames.push(input.slice(start));
        return frames;
    }
}
