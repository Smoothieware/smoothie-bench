// External
import { describe, expect, it } from 'vitest';

// Ours
import { classify_path, resolve_escape, resolve_key, SurfaceStack } from '../workshop/input_context';
import type { EscapeFacts, InteractionContext, KeyFacts, SurfaceId } from '../workshop/input_context';

const QUIET: EscapeFacts = { in_progress: null, surfaces: [], is_pendant_open: false, is_dock_open: false, instrument: null, is_laptop_open: false, view: 'room', group_size: 0, has_selection: false, can_step_up: false };
const context = (extra: Partial<InteractionContext> = {}): InteractionContext => ({ ...QUIET, scene_serial: 1, last_target: null, focus: 'none', gesture: 0, ...extra });
const key = (name: string, extra: Partial<KeyFacts> = {}): KeyFacts => ({ key: name, ctrl: false, meta: false, alt: false, shift: false, is_repeat: false, is_composing: false, is_consumed: false, ...extra });

describe('the Escape chain', () => {
    it('takes one row, in the documented order', () => {
        const everything: EscapeFacts = { in_progress: 'pointer', surfaces: ['help', 'menu'], is_pendant_open: true, is_dock_open: true, instrument: 'probe', is_laptop_open: true, view: 'machine', group_size: 2, has_selection: true, can_step_up: true };
        const steps: string[] = [];
        let facts: EscapeFacts = everything;
        const peel: Array<[string, Partial<EscapeFacts>]> = [
            ['cancel_pointer', { in_progress: null }], ['close_surface', { surfaces: ['help'] }], ['close_surface', { surfaces: [] }],
            ['close_pendant', { is_pendant_open: false }], ['close_dock', { is_dock_open: false }], ['put_down_tool', { instrument: null }],
            ['close_laptop', { is_laptop_open: false }], ['leave_view', { view: 'room' }], ['clear_group', { group_size: 0 }],
            ['clear_selection', { has_selection: false }], ['step_up', { can_step_up: false }], ['none', {}],
        ];
        for (const [expected, change] of peel) {
            steps.push(resolve_escape(facts).kind);
            expect(steps[steps.length - 1]).toBe(expected);
            facts = { ...facts, ...change };
        }
    });
    it('closes the topmost surface by opening order, not by a fixed list', () => {
        expect(resolve_escape({ ...QUIET, surfaces: ['settings', 'menu'] })).toEqual({ kind: 'close_surface', id: 'menu' });
        expect(resolve_escape({ ...QUIET, surfaces: ['menu', 'settings'] })).toEqual({ kind: 'close_surface', id: 'settings' });
    });
    it('cancels a keyboard move and a dial edit before closing anything', () => {
        expect(resolve_escape({ ...QUIET, in_progress: 'keyboard_move', surfaces: ['help'] }).kind).toBe('cancel_keyboard_move');
        expect(resolve_escape({ ...QUIET, in_progress: 'dial', view: 'machine' }).kind).toBe('cancel_dial');
    });
});

describe('who receives a key', () => {
    it('lets a modal answer its own Escape before the room view sees a key', () => {
        const outcome = resolve_key(key('Escape'), context({ surfaces: ['help'], view: 'machine', instrument: 'probe' }));
        expect(outcome).toEqual({ kind: 'dispatch', effect: { kind: 'escape', step: { kind: 'close_surface', id: 'help' } } });
        // Arrows beneath an open menu belong to the menu.
        expect(resolve_key(key('ArrowLeft'), context({ surfaces: ['menu'], view: 'machine' }))).toEqual({ kind: 'pass' });
        expect(resolve_key(key('n'), context({ surfaces: ['help'] }))).toEqual({ kind: 'pass' });
    });
    it('lets the key that opened a surface close it, once', () => {
        expect(resolve_key(key('?'), context({ surfaces: ['help'] })).kind).toBe('dispatch');
        expect(resolve_key(key('?', { is_repeat: true }), context({ surfaces: ['help'] }))).toEqual({ kind: 'consume' });
        expect(resolve_key(key('s'), context({ surfaces: ['help'] }))).toEqual({ kind: 'pass' });
    });
    it('consumes an Escape repeat so that a held key leaves one level only', () => {
        expect(resolve_key(key('Escape', { is_repeat: true }), context({ view: 'machine' }))).toEqual({ kind: 'consume' });
        expect(resolve_key(key('Escape'), context({ view: 'machine' })).kind).toBe('dispatch');
    });
    it('passes Escape on when there is nothing to step back from', () => {
        expect(resolve_key(key('Escape'), context())).toEqual({ kind: 'pass' });
    });
    it('keeps native editing in a text field and still halts elsewhere', () => {
        const text = context({ focus: 'text' });
        for (const name of ['ArrowLeft', 'n', 'Enter', 'Delete', 'Backspace', '?']) expect(resolve_key(key(name), text)).toEqual({ kind: 'pass' });
        expect(resolve_key(key('x', { ctrl: true }), text)).toEqual({ kind: 'pass' });
        expect(resolve_key(key('z', { ctrl: true }), text)).toEqual({ kind: 'pass' });
        expect(resolve_key(key('x', { ctrl: true }), context())).toEqual({ kind: 'dispatch', effect: { kind: 'halt' } });
        expect(resolve_key(key('x', { ctrl: true }), context({ surfaces: ['settings'] })).kind).toBe('dispatch');
    });
    it('ignores composing text, consumed events and browser shortcuts', () => {
        expect(resolve_key(key('Enter', { is_composing: true }), context())).toEqual({ kind: 'pass' });
        expect(resolve_key(key('Escape', { is_composing: true }), context({ view: 'machine' }))).toEqual({ kind: 'pass' });
        expect(resolve_key(key('n', { is_consumed: true }), context())).toEqual({ kind: 'pass' });
        expect(resolve_key(key('c', { ctrl: true }), context())).toEqual({ kind: 'pass' });
        expect(resolve_key(key('n', { alt: true }), context())).toEqual({ kind: 'pass' });
        expect(resolve_key(key('r', { ctrl: true }), context())).toEqual({ kind: 'pass' });
    });
    it('gives a focused button its Enter and a list its letters', () => {
        expect(resolve_key(key('Enter'), context({ focus: 'button' }))).toEqual({ kind: 'pass' });
        expect(resolve_key(key('n'), context({ focus: 'button' })).kind).toBe('dispatch');
        expect(resolve_key(key('n'), context({ focus: 'widget' }))).toEqual({ kind: 'pass' });
    });
    it('does not repeat toggles, deletes and halts', () => {
        for (const name of ['Delete', 'g', 'h', 's', 'i', 'm', 'Enter']) expect(resolve_key(key(name, { is_repeat: true }), context())).toEqual({ kind: 'consume' });
        expect(resolve_key(key('n', { is_repeat: true }), context()).kind).toBe('dispatch');
        expect(resolve_key(key('x', { ctrl: true, is_repeat: true }), context())).toEqual({ kind: 'consume' });
        expect(resolve_key(key('x', { is_repeat: true }), context({ view: 'machine' }))).toEqual({ kind: 'consume' });
    });
    it('routes a keyboard move before any room action and leaves a dial its arrows', () => {
        expect(resolve_key(key('ArrowLeft'), context({ in_progress: 'keyboard_move' }))).toEqual({ kind: 'dispatch', effect: { kind: 'keyboard_move_key' } });
        expect(resolve_key(key('PageUp'), context({ in_progress: 'dial', view: 'machine' }))).toEqual({ kind: 'pass' });
    });
    it('leaves the keys to an open laptop or pendant', () => {
        expect(resolve_key(key('n'), context({ is_laptop_open: true }))).toEqual({ kind: 'pass' });
        expect(resolve_key(key('z', { ctrl: true }), context({ is_pendant_open: true }))).toEqual({ kind: 'pass' });
    });
    it('offers a machine view the key before the room does', () => {
        expect(resolve_key(key('u'), context({ view: 'machine' }))).toEqual({ kind: 'dispatch', effect: { kind: 'room_key', via_view: true, action: null } });
        const rotate = resolve_key(key('r'), context({ view: 'machine' }));
        expect(rotate).toEqual({ kind: 'dispatch', effect: { kind: 'room_key', via_view: true, action: { kind: 'rotate', degrees: 15 } } });
    });
    it('lets a parcel use its own keys unless a card is open above it', () => {
        expect(resolve_key(key('Enter'), context({ view: 'parcel' })).kind).toBe('dispatch');
        expect(resolve_key(key('Enter'), context({ view: 'parcel', surfaces: ['help'] }))).toEqual({ kind: 'pass' });
    });
});

describe('what a control is', () => {
    const path = (element: Element): EventTarget[] => { const nodes: EventTarget[] = []; for (let node: Element | null = element; node; node = node.parentElement) nodes.push(node); return nodes; };
    const make = (html: string): HTMLElement => { const host = document.createElement('div'); host.innerHTML = html; document.body.append(host); return host; };
    it('resolves an icon inside a button or a link to its real action', () => {
        const host = make('<button id="b"><svg><path id="p"></path></svg></button><a id="a" href="/x"><span><i id="i"></i></span></a>');
        expect(classify_path(path(host.querySelector('#p')!))).toBe('button');
        expect(classify_path(path(host.querySelector('#i')!))).toBe('link');
        host.remove();
    });
    it('treats an input inside a custom component as text', () => {
        const host = make('<div role="group"><label><span id="s">Name</span><input id="t" type="text"></label></div>');
        expect(classify_path(path(host.querySelector('#t')!))).toBe('text');
        expect(classify_path(path(host.querySelector('#s')!))).toBe('none');
        host.remove();
    });
    it('knows editable content, widgets, a plain canvas and an anchor without a target', () => {
        const host = make('<div contenteditable="true"><b id="e"></b></div><select id="l"></select><input id="r" type="range"><input id="c" type="checkbox"><canvas id="v"></canvas><a id="n">no</a><div role="searchbox" id="q"></div>');
        expect(classify_path(path(host.querySelector('#e')!))).toBe('text');
        expect(classify_path(path(host.querySelector('#l')!))).toBe('widget');
        expect(classify_path(path(host.querySelector('#r')!))).toBe('widget');
        expect(classify_path(path(host.querySelector('#c')!))).toBe('button');
        expect(classify_path(path(host.querySelector('#v')!))).toBe('none');
        expect(classify_path(path(host.querySelector('#n')!))).toBe('none');
        expect(classify_path(path(host.querySelector('#q')!))).toBe('text');
        host.remove();
    });
});

describe('the surface stack', () => {
    const none: Record<SurfaceId, boolean> = { menu: false, trash: false, inventory: false, help: false, settings: false, plate: false };
    it('orders surfaces by when they opened', () => {
        const stack = new SurfaceStack();
        stack.sync({ ...none, settings: true });
        stack.sync({ ...none, settings: true, menu: true });
        expect(stack.list).toEqual(['settings', 'menu']);
        expect(stack.top).toBe('menu');
        stack.sync({ ...none, settings: true });
        expect(stack.top).toBe('settings');
        stack.sync({ ...none });
        expect(stack.top).toBeNull();
    });
    it('remembers the opener only while it can still take focus', () => {
        const stack = new SurfaceStack();
        const opener = document.createElement('button');
        document.body.append(opener);
        stack.sync({ ...none, help: true }, opener);
        expect(stack.opener_of('help')).toBe(opener);
        opener.disabled = true;
        expect(stack.opener_of('help')).toBeNull();
        opener.disabled = false;
        opener.remove();
        expect(stack.opener_of('help')).toBeNull();
    });
    it('gives a later opening a higher serial', () => {
        const stack = new SurfaceStack();
        stack.sync({ ...none, help: true });
        const first = stack.serial_of('help');
        stack.sync({ ...none });
        stack.sync({ ...none, help: true });
        expect(stack.serial_of('help')).toBeGreaterThan(first);
    });
});
