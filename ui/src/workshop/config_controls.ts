/**
 * Which output controls a board's configuration justifies: only what `config.ini` declares is offered. Switches are
 * driven by their own on and off codes (third_party/SmoothieV2/Firmware/src/modules/tools/switch/Switch.cpp); the laser
 * power scale is `M221 S<percent>` (modules/tools/laser/Laser.cpp).
 */
export interface SwitchControl {
    /** Names of the switches that answer to these codes. */
    name: string;
    /** Code that turns it on. */
    on: string;
    /** Code that turns it off. */
    off: string;
    /** The largest S level the output takes with the on code, or null for plain on and off. */
    max_level: number | null;
}

/** The outputs of a board. */
export interface ConfigControls {
    /** Switch outputs. */
    switches: SwitchControl[];
    /** A laser module is enabled. */
    has_laser: boolean;
}

/** Key and value pairs of one section, comments removed. */
function section(text: string, name: string): Map<string, string> {
    const values = new Map<string, string>();
    let is_inside = false;
    for (const raw of text.split('\n')) {
        const line = (raw.split('#')[0] ?? '').trim();
        if (line.startsWith('[')) { is_inside = line === `[${name}]`; continue; }
        const equals = line.indexOf('=');
        if (is_inside && equals > 0) values.set(line.slice(0, equals).trim(), line.slice(equals + 1).trim());
    }
    return values;
}

/** Reads the outputs from a configuration text. */
export function config_controls(text: string): ConfigControls {
    const values = section(text, 'switch');
    const switches: SwitchControl[] = [];
    for (const [key, value] of values) {
        if (!key.endsWith('.enable') || value !== 'true') continue;
        const name = key.slice(0, -'.enable'.length);
        const on = values.get(`${name}.input_on_command`), off = values.get(`${name}.input_off_command`);
        if (on === undefined || off === undefined) continue;
        const kind = values.get(`${name}.output_type`);
        const max_level = kind === 'hwpwm' ? 100 : kind === 'sigmadeltapwm' ? 255 : null;
        const same = switches.find(found => found.on === on && found.off === off);
        if (same === undefined) switches.push({ name, on, off, max_level });
        else { same.name = `${same.name}, ${name}`; same.max_level ??= max_level; }
    }
    return { switches, has_laser: section(text, 'laser').get('enable') === 'true' };
}

/** The line that turns a switch on, at a level when it takes one. */
export function switch_on_line(control: SwitchControl, level: number | null): string {
    if (control.max_level === null || level === null || !Number.isFinite(level)) return control.on;
    return `${control.on} S${Math.min(control.max_level, Math.max(0, level))}`;
}

/** The line that scales laser power. */
export function laser_scale_line(percent: number): string {
    return `M221 S${Math.round(percent)}`;
}
