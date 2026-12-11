import { describe, expect, it } from 'vitest';

import type { BoardView, Item } from '@shared-types/generated';
import { BoardControlService } from '../services/BoardControlService';
import { pause_all, powered_boards, reached_by, stop_all } from '../workshop/stop_all';

const board = (id: string) => ({ definition: { board_id: id }, urls: [{ name: 'ws', url: 'http://127.0.0.1:1' }] }) as unknown as BoardView;
const machine = (id: string, powered: boolean) => ({ state: { powered }, kind: { machine: { board_ids: [id] } } }) as unknown as Item;

class FakeSocket extends EventTarget {
    public sent: string[] = [];
    public send(text: string): void { this.sent.push(text); }
    public close(): void { /* nothing to release */ }
}

describe('stop all machines', () => {
    it('picks only the boards of switched-on machines', () => {
        const found = powered_boards([machine('a', true), machine('b', false)], [board('a'), board('b')]);
        expect(found.map(entry => entry.definition.board_id)).toEqual(['a']);
    });
    it('sends Ctrl+X to each board and says so', async () => {
        const socket = new FakeSocket();
        const control = new BoardControlService(() => { setTimeout(() => socket.dispatchEvent(new Event('open'))); return socket as unknown as WebSocket; });
        expect(await stop_all(control, [board('a')])).toContain('Halted 1 machine.');
        // A realtime character goes alone: see `framed`.
        expect(socket.sent).toEqual(['\x18']);
    });
    it('pauses with the hold character and only reaches the bench of the pedal', async () => {
        const socket = new FakeSocket();
        const control = new BoardControlService(() => { setTimeout(() => socket.dispatchEvent(new Event('open'))); return socket as unknown as WebSocket; });
        expect(await pause_all(control, [board('a')], true)).toBe('Paused 1 machine.');
        expect(socket.sent).toEqual(['!']);
    });
    it('reaches the nearest bench with a switched-on machine, also from the pegboard', () => {
        const pedal = { location: { wall: { slot: 'one' } }, kind: 'accessory', state: { powered: false } } as unknown as Item;
        const mill = (slot: string, powered = true) => ({ location: { surface: { slot } }, kind: { machine: { board_ids: [] } }, state: { powered } }) as unknown as Item;
        const near = mill('two');
        expect(reached_by([mill('one', false), near, mill('three')], ['one', 'two', 'three'], pedal)).toEqual([near]);
        expect(reached_by([near], ['one', 'two'], { ...pedal, location: 'trash' } as unknown as Item)).toEqual([]);
    });
});
