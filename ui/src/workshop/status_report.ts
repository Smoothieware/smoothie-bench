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
    return text.split(',').map(Number).filter(value => Number.isFinite(value));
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
        const [first = null, second = null, third = null] = values;
        if (name === 'MPos') report.machine_mm = values;
        else if (name === 'WPos') report.work_mm = values;
        else if (name === 'F') {
            const is_moving = values.length > 2;
            report.current_feed = is_moving ? first : null;
            report.requested_feed = is_moving ? second : first;
            report.override_percent = is_moving ? third : second;
        } else if (name === 'S') report.s_value = first;
        else if (name === 'L') report.laser_power = first;
        else if (name === 'SD') report.job = first === null || second === null ? null : { elapsed_s: first, percent: second };
        else if (first !== null && second !== null) report.temperatures.push({ name, current_c: first, target_c: second });
    }
    return report;
}
