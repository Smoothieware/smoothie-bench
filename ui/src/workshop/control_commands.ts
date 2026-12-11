/**
 * The command lines the in-game control program sends to the board. Each is checked against the firmware source
 * (third_party/SmoothieV2/Firmware/src/Consoles.cpp and CommandShell.cpp): `$J` jog (with `-r` it answers `ok` when done),
 * `$H` home, `!` feed hold and `~` resume (only at the start of a line), Ctrl+X halt with an alarm, `$X` unlock,
 * `play <file>` and `?` for a status report.
 */
export const HOME = '$H';
/** Feed hold; the firmware accepts it only as the first character of a line. */
export const HOLD = '!';
/** Resume after a hold. */
export const RESUME = '~';
/** Ctrl+X: halts the machine; it then needs an unlock. */
export const ABORT = '\x18';
/** Clears an alarm or halt. */
export const UNLOCK = '$X';
/** Makes the current position X0 Y0 of the first work coordinate system (G54). */
export const ZERO_XY = 'G10 L20 P1 X0 Y0';
/** Makes the current height Z0 of the first work coordinate system. */
export const ZERO_Z = 'G10 L20 P1 Z0';
/** Rapid to X0 Y0 at the present height. */
export const GO_XY_ZERO = 'G90 G0 X0 Y0';
/** Asks for a status report. */
export const STATUS = '?';

/** The axes the jog pad moves. */
export type JogAxis = 'X' | 'Y' | 'Z';

/** A relative jog of one axis, waiting for completion (`-r`). */
export function jog_line(axis: JogAxis, distance_mm: number, feed_mm_min: number): string {
    const sign = distance_mm < 0 ? '-' : '';
    return `$J -r ${axis}${sign}${Math.abs(distance_mm)} F${Math.round(feed_mm_min)}`;
}

/** Plays a file that is on the board's card. */
export function play_line(path: string): string {
    return `play ${path}`;
}

/** Machine states the status report can name. */
export type MachineState = 'idle' | 'run' | 'hold' | 'alarm' | 'home' | 'jog' | 'unknown';

/** The state word of a `?` reply such as `<Idle|MPos:0.000,0.000,0.000|...>`, or null for any other text. */
export function parse_status(text: string): MachineState | null {
    const found = /<([A-Za-z]+)[|:>]/.exec(text);
    if (found === null) return null;
    const word = (found[1] ?? '').toLowerCase();
    return word === 'idle' || word === 'run' || word === 'hold' || word === 'alarm' || word === 'home' || word === 'jog' ? word : 'unknown';
}

/** Which controls make sense in a state (never offer Resume while running, or Jog during an alarm). */
export function allowed(state: MachineState | null): { jog: boolean; home: boolean; hold: boolean; resume: boolean; unlock: boolean; play: boolean } {
    const idle = state === 'idle' || state === null || state === 'unknown';
    return { jog: idle, home: idle, hold: state === 'run' || state === 'home' || state === 'jog', resume: state === 'hold', unlock: state === 'alarm', play: idle };
}

/** A pendant's wheel may click while a jog is still running (the firmware queues or refuses it); never in an alarm, hold or homing. */
export function pendant_can_jog(state: MachineState | null): boolean {
    return state !== 'alarm' && state !== 'hold' && state !== 'home';
}

/** Ctrl+Y: ends a continuous jog. While the machine is halted the firmware treats it as an unlock, so never send it then. */
export const STOP_JOG = '\x19';

/** A jog of one axis that runs until `STOP_JOG`; only the sign of the distance matters. */
export function continuous_jog_line(axis: JogAxis, direction: 1 | -1, feed_mm_min: number): string {
    return `$J -c ${axis}${direction} F${Math.round(feed_mm_min)}`;
}

/** Whether a board's configuration file turns grbl mode on. */
export function is_grbl_config(text: string): boolean {
    const general = /^\[general\][^[]*/m.exec(text)?.[0] ?? '';
    return /^\s*grbl_mode\s*=\s*true\b/m.test(general);
}

/** Homes one axis; which code does that depends on the board's grbl mode (the other one parks instead). */
export function home_axis_line(axis: JogAxis, is_grbl: boolean): string {
    return `${is_grbl ? 'G28.2' : 'G28'} ${axis}0`;
}
