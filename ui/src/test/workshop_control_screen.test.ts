import { describe, expect, it } from 'vitest';

import type { BoardView } from '@shared-types/generated';
import { board_endpoints, control_screen_of_tag, dock_width, embed_url, profile_params, interface_set_for, panel_button_of_tag } from '../workshop/control_screen';

const BOARD = { urls: [{ name: 'HTTP', url: 'http://127.0.0.1:9014', is_lan: false }, { name: 'WebSocket', url: 'ws://127.0.0.1:9015', is_lan: false }] } as unknown as BoardView;

describe('control screen helpers', () => {
    it('reads screen and button tags', () => {
        expect(control_screen_of_tag('screen:control:5.0')?.preset).toBe('panel-landscape');
        expect(control_screen_of_tag('screen:control:3.49')?.preset).toBe('long-bar-landscape');
        expect(control_screen_of_tag('screen:control:7')).toBeNull();
        expect(control_screen_of_tag(null)).toBeNull();
        expect(panel_button_of_tag('button:vacuum')).toBe('vacuum');
        expect(panel_button_of_tag('button:')).toBeNull();
    });
    it('picks the interface set by process', () => {
        const of = (...p: string[]) => interface_set_for({ processes: p.map(process => ({ process, tool_mount: null })), peripherals: [] } as never);
        expect(of('extrusion', 'milling')).toBe('printer');
        expect(of('laser')).toBe('laser');
        expect(of('milling')).toBe('cnc');
        expect(of()).toBe('universal');
    });
    it('builds the embed address from the board', () => {
        expect(board_endpoints(BOARD)).toEqual({ ws: 'ws://127.0.0.1:9015', http: 'http://127.0.0.1:9014' });
        const url = embed_url(control_screen_of_tag('screen:control:5.0')!, 'cnc', BOARD);
        expect(url.startsWith('/control/?')).toBe(true);
        expect(url).toContain('embed=1');
        expect(url).toContain('ws=ws%3A%2F%2F127.0.0.1%3A9015%2Fcommand');
        expect(embed_url(control_screen_of_tag('screen:control:5.0')!, 'cnc', null)).not.toContain('ws=');
    });
    it('describes the machine to the embedded app by its axes and outputs', () => {
        expect(profile_params(null)).toEqual({ axes: 'XYZ', outputs: '' });
        const machine = { axes: [{ axis_id: 'x' }, { axis_id: 'y' }, { axis_id: 'z' }, { axis_id: 'a' }], peripherals: [{ type: 'spindle' }, { type: 'heater', kind: 'bed' }, { type: 'heater', kind: 'chamber' }, { type: 'fan' }] };
        expect(profile_params(machine as never)).toEqual({ axes: 'XYZA', outputs: 'spindle,bed,fan' });
        expect(embed_url(control_screen_of_tag('screen:control:5.0')!, 'cnc', null, machine as never)).toContain('axes=XYZA');
    });
    it('sizes the dock within the viewport', () => {
        const screen = control_screen_of_tag('screen:control:5.0')!;
        expect(dock_width(screen, 1920)).toBe(560);
        expect(dock_width(screen, 1000)).toBe(420);
        expect(dock_width(screen, 400)).toBe(320);
    });
});
