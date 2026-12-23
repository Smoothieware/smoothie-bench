// Ours
import { BoardControlService } from '../services/BoardControlService';
import type { BoardView, MachineDefinition } from '@shared-types/generated';

/** The standard smoothie-control screens a machine panel can carry (tag suffix, display preset, aspect). */
export interface ControlScreenSize {
    /** Tag suffix in `screen:control:<size>`. */
    readonly size: '5.0' | '3.49' | '2.41';
    /** smoothie-control display preset id (`web/src/display_presets.ts`). */
    readonly preset: string;
    /** Width and height in the screen's own pixels. */
    readonly width: number;
    readonly height: number;
}

export const CONTROL_SCREENS: readonly ControlScreenSize[] = [
    { size: '5.0', preset: 'panel-landscape', width: 800, height: 480 },
    { size: '3.49', preset: 'long-bar-landscape', width: 640, height: 172 },
    { size: '2.41', preset: 'small-panel', width: 600, height: 450 },
];

/** The control screen a mesh tag names (`screen:control:5.0`), or null for any other tag. */
export function control_screen_of_tag(tag: unknown): ControlScreenSize | null {
    if (typeof tag !== 'string' || !tag.startsWith('screen:control:')) return null;
    return CONTROL_SCREENS.find(screen => screen.size === tag.slice('screen:control:'.length)) ?? null;
}

/** The panel button a mesh tag names (`button:vacuum` gives `vacuum`), or null. */
export function panel_button_of_tag(tag: unknown): string | null {
    return typeof tag === 'string' && tag.startsWith('button:') && tag.length > 7 ? tag.slice(7) : null;
}

/** The smoothie-control interface set that suits a machine, from what it does. */
export function interface_set_for(definition: Pick<MachineDefinition, 'processes' | 'peripherals'>): string {
    const processes = definition.processes.map(selection => selection.process);
    if (processes.includes('extrusion')) return 'printer';
    if (processes.includes('laser')) return 'laser';
    if (processes.includes('plotting')) return 'plotter';
    if (processes.includes('milling')) return 'cnc';
    return 'universal';
}

/** Width in CSS pixels of the dock that shows a screen, for a viewport width. */
export function dock_width(screen: ControlScreenSize, viewport_px: number): number {
    const wanted = screen.width <= 640 ? 520 : 560;
    return Math.round(Math.max(320, Math.min(wanted, viewport_px * 0.42)));
}

/** One redirect lookup for the laptop, physical controls and embedded app. Extra ports can be in any order. */
export function board_endpoints(board: BoardView): { ws: string | null; http: string | null } {
    const ws = board.urls.find(entry => /^(?:ws|websocket)$/i.test(entry.name)) ?? board.urls.find(entry => /^wss?:\/\//i.test(entry.url));
    const http = board.urls.find(entry => /^https?$/i.test(entry.name));
    return { ws: ws?.url ?? null, http: http?.url ?? null };
}

/** A host connection goes to the firmware console, never the bench event socket. */
export function command_endpoint(board: BoardView): string | null {
    const { ws } = board_endpoints(board);
    if (!ws) return null;
    try { return BoardControlService.command_url(ws); }
    catch { return null; }
}

/** The axes and output channels of a machine, as the embedded app's board profile wants them (`axes=XYZ&outputs=hotend,bed`). */
export function profile_params(definition: Pick<MachineDefinition, 'axes' | 'peripherals'> | null): { axes: string; outputs: string } {
    if (definition === null) return { axes: 'XYZ', outputs: '' };
    const axes = definition.axes.map(axis => axis.axis_id.toUpperCase()).filter(letter => letter.length === 1 && 'XYZABC'.includes(letter)).join('');
    const outputs = new Set<string>();
    for (const peripheral of definition.peripherals) {
        if (peripheral.type === 'heater' && (peripheral.kind === 'hotend' || peripheral.kind === 'bed')) outputs.add(peripheral.kind);
        else if (peripheral.type === 'fan' || peripheral.type === 'spindle') outputs.add(peripheral.type);
    }
    return { axes: axes === '' ? 'XYZ' : axes, outputs: [...outputs].join(',') };
}

/** The address of the embedded smoothie-control app for a machine's board (relative to the bench origin). */
export function embed_url(screen: ControlScreenSize, interface_id: string, board: BoardView | null, definition: Pick<MachineDefinition, 'axes' | 'peripherals'> | null = null): string {
    const params = new URLSearchParams({ embed: '1', display: screen.preset, interface: interface_id, generation: 'v2', ...profile_params(definition) });
    if (board !== null) {
        const { http } = board_endpoints(board);
        const ws = command_endpoint(board);
        // smoothie-control accepts a board's WebSocket only at its `/command` console path.
        if (ws !== null) params.set('ws', ws);
        else if (http !== null) params.set('http', http);
    }
    return `/control/?${params.toString()}`;
}

/** A board may keep its session and ports when a new firmware process replaces it. */
export function board_instance(board: BoardView | null | undefined): string | null {
    if (!board || !board.session_id || board.status.state !== 'running') return null;
    return JSON.stringify([board.definition.board_id, board.session_id, board.status.pid, board.status.started_at, board.status.restarts, board_endpoints(board).ws]);
}
