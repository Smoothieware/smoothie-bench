// External
import { describe, expect, it } from 'vitest';

// Ours
import { allowed_actions, board_problem, url_of } from '../format/board_state';
import { is_board_page, is_board_view } from '../services/board_guards';
import type { ServiceError } from '../services/result';

/** SYNTHETIC refusal. */
function refusal(code: string, details?: unknown): ServiceError {
    return { code, message: 'server words', details, is_retryable: false };
}

/** SYNTHETIC board. */
const board = {
    definition: { board_id: 'board0', machine_id: 'mill', name: '' }, status: { state: 'stopped' },
    urls: [{ name: 'http', url: 'http://127.0.0.1:9014/', is_lan: false }], is_lan_exposed: false, session_id: null,
};

describe('boards', () => {
    it('offers the actions a state takes', () => {
        expect(allowed_actions('stopped')).toEqual({ start: true, stop: false, restart: false, remove: true });
        expect(allowed_actions('running')).toEqual({ start: false, stop: true, restart: true, remove: false });
        expect(allowed_actions('starting')).toEqual({ start: false, stop: true, restart: false, remove: false });
        expect(allowed_actions('failed').start).toBe(true);
    });

    it('words each start refusal and links to the config page when it is about config.ini', () => {
        expect(board_problem(refusal('port_in_use', { port: 9014, owner: { pid: 7, process_name: 'nc' } })).text).toContain('nc (pid 7)');
        expect(board_problem(refusal('port_in_use', { port: 9014, owner: { board_id: 'board1' } })).text).toContain('board1');
        expect(board_problem(refusal('multi_board_unsupported')).text).toContain('stop it first');
        expect(board_problem(refusal('config_missing')).is_config).toBe(true);
        expect(board_problem(refusal('config_rejected', { module: 'panel', line: 4 }))).toMatchObject({ is_config: true, line: 4 });
        expect(board_problem(refusal('firmware_missing'))).toEqual({ text: 'server words', is_config: false, line: null });
    });

    it('accepts boards and refuses a malformed answer', () => {
        expect(is_board_view(board)).toBe(true);
        expect(is_board_page({ items: [board] })).toBe(true);
        expect(is_board_page({ items: [{ ...board, urls: [{}] }] })).toBe(false);
        expect(url_of(board as never, 'http')).toBe('http://127.0.0.1:9014/');
        expect(url_of(board as never, 'ftp')).toBeNull();
    });
});
