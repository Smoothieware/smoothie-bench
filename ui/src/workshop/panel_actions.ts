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
