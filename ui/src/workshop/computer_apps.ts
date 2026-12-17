/** How an app gets its content. */
export type AppSource = { kind: 'slot' } | { kind: 'page'; path: string } | { kind: 'tool' };

/** One program on the computer's desktop. */
export interface ComputerApp {
    /** Stable id, also the slot name for slot apps. */
    id: string;
    /** Label under the icon and in the taskbar. */
    title: string;
    /** Where the content comes from. */
    source: AppSource;
    /** Only shown once a machine was ordered. */
    needs_machine: boolean;
}

/** Every app of the desktop (plan 21 section 21.8). Existing pages are embedded with `?embed=1`, which hides the application chrome. */
export const COMPUTER_APPS: readonly ComputerApp[] = [
    { id: 'browser', title: 'Shop', source: { kind: 'slot' }, needs_machine: false },
    { id: 'control', title: 'Machine control', source: { kind: 'slot' }, needs_machine: true },
    { id: 'monitor', title: 'Machine monitor', source: { kind: 'slot' }, needs_machine: true },
    { id: 'inventory', title: 'Inventory', source: { kind: 'slot' }, needs_machine: false },
    { id: 'camera', title: 'Camera viewer', source: { kind: 'slot' }, needs_machine: true },
    { id: 'simulation', title: 'Simulation', source: { kind: 'page', path: '/simulation' }, needs_machine: true },
    { id: 'builder', title: 'Machine builder', source: { kind: 'page', path: '/configuration' }, needs_machine: false },
    { id: 'boards', title: 'Boards and files', source: { kind: 'page', path: '/boards' }, needs_machine: false },
    { id: 'recordings', title: 'Recordings', source: { kind: 'page', path: '/recordings' }, needs_machine: false },
    { id: 'settings', title: 'Settings', source: { kind: 'page', path: '/settings' }, needs_machine: false },
    { id: 'feeds', title: 'Feeds and speeds', source: { kind: 'tool' }, needs_machine: false },
    { id: 'notes', title: 'Notes', source: { kind: 'tool' }, needs_machine: false },
    { id: 'calculator', title: 'Calculator', source: { kind: 'tool' }, needs_machine: false },
];

/** The URL an embedded page loads from, with the embed flag. */
export function embed_url(path: string): string {
    return `${path}${path.includes('?') ? '&' : '?'}embed=1`;
}

/** The apps visible on the desktop. */
export function visible_apps(has_machine: boolean, is_developer = false): ComputerApp[] {
    // The Simulation page is a developer's window on the simulator: the player watches the machine in the room.
    return COMPUTER_APPS.filter(app => (has_machine || !app.needs_machine) && (is_developer || app.id !== 'simulation'));
}
