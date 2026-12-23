import type { PeripheralView } from '@shared-types/generated';

/** What a panel button does on the simulated board: the G-code (or console command) for switching it on and off. */
const PANEL_COMMANDS: Record<string, { on: string; off: string }> = {
    fan: { on: 'M106 S255', off: 'M107' },
    bed: { on: 'M140 S60', off: 'M140 S0' },
    pause: { on: '!', off: '~' },
};

/** The command a panel button sends when it turns on or off, or null when the button has no function the simulated board can carry out. */
export function panel_command(name: string, turn_on: boolean): string | null {
    const entry = PANEL_COMMANDS[name];
    return entry === undefined ? null : turn_on ? entry.on : entry.off;
}

/** A single identified heater must report a numeric setpoint. Duty can be zero while hot. */
export function bed_target(outputs: readonly PeripheralView[]): number | null {
    const beds = outputs.filter(one => one.kind === 'heater' && /bed/i.test(one.peripheral_id));
    if (beds.length !== 1) return null;
    if (beds[0]?.heater) return beds[0].heater.target_c;
    const value = /(?:^|\s)target=(\d+(?:\.\d+)?)(?:\s|$)/.exec(beds[0]?.detail ?? '');
    return value && Number.isFinite(Number(value[1])) ? Number(value[1]) : null;
}

/** A different controller setting a different nonzero temperature cannot confirm this command. */
export function bed_confirmed(outputs: readonly PeripheralView[], turn_on: boolean): boolean {
    const value = bed_target(outputs);
    return value !== null && Math.abs(value - (turn_on ? 60 : 0)) < 0.05;
}
