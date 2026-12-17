// External
import { describe, expect, it } from 'vitest';
import type { BoardView, ProcessStatus, ServerSettingsView, SetupStatus } from '@shared-types/generated';

// Ours
import { done_steps, first_open_step, start_checks } from '../format/first_run';
import { is_restartable, memory_text, process_label } from '../format/process_row';
import { is_process_page, is_server_settings, is_setup_status } from '../services/system_guards';

/** SYNTHETIC status. */
const status: SetupStatus = {
    is_first_run: true, machine_count: 0, board_count: 0, firmware_state: 'ok', api_bind: '', data_dir_display: '~/x',
    next_step: 'create_machine',
};
/** SYNTHETIC simulator. */
const simulator: ProcessStatus = {
    process_id: 'sim_mill', kind: 'simulator', subject: 'mill', state: 'running', pid: 5, started_at: null, restarts: 0,
    last_exit: null, rss_bytes: 3 * 1024 * 1024, cpu_percent: 1,
};

describe('first run', () => {
    it('opens at the first step with something left', () => {
        expect(first_open_step({ ...status, firmware_state: 'missing' })).toBe('firmware');
        expect(first_open_step(status)).toBe('machine');
        expect(first_open_step({ ...status, machine_count: 1 })).toBe('board');
        expect(first_open_step({ ...status, machine_count: 1, board_count: 1 })).toBe('start');
        expect(done_steps({ ...status, firmware_state: 'unpinned_allowed' }).firmware).toBe(true);
        expect(done_steps({ ...status, firmware_state: 'mismatch' }).firmware).toBe(false);
    });

    it('ticks the start checklist from the board and the processes', () => {
        expect(start_checks(null, []).every(check => !check.is_met)).toBe(true);
        const board = { definition: { board_id: 'board0', machine_id: 'mill' }, status: { state: 'running', pid: 4 }, session_id: 'live_mill' };
        expect(start_checks(board as unknown as BoardView, [simulator], 3, true).every(check => check.is_met)).toBe(true);
        expect(start_checks(board as unknown as BoardView, [], 3).map(check => check.is_met)).toEqual([true, false, true, true, false, true]);
    });

    it('words processes and checks the answers', () => {
        expect(memory_text(0)).toBe('-');
        expect(memory_text(simulator.rss_bytes)).toBe('3.0 MiB');
        expect(process_label(simulator)).toBe('simulator mill');
        expect(is_restartable(simulator)).toBe(true);
        expect(is_restartable({ ...simulator, kind: 'firmware' })).toBe(false);
        expect(is_process_page({ items: [simulator] })).toBe(true);
        expect(is_process_page({ items: [{}] })).toBe(false);
        expect(is_setup_status(status)).toBe(true);
        expect(is_setup_status({})).toBe(false);
    });
});

describe('settings readback', () => {
    it('checks the shutdown gate and supervisor deadline range', () => {
        const settings: ServerSettingsView = {
            api: { bind: '127.0.0.1', port: 9000, allow_shutdown_endpoint: false, serve_ui: true, ui_dir: '' },
            paths: { data_dir: '' }, boards: { port_base: 9014, firmware: '', allow_unpinned_firmware: false, autostart: true, emulation: 'exact', fastboard: '' }, render: { backend: 'auto', processes: 1 }, shutdown: { board_ms: 3000, simulator_ms: 5000 },
            session: { strict_compatibility: false, on_board_restart: 'keep_workpiece' },
            workpiece: { default_pitch_mm: 0.1 },
            pace: { window_us: 100000, probe_window_us: 50, is_auto_resume: true, lag_engage_us: 250000, lag_release_us: 100000 },
            resolution: { default_mode: 'optimized', target_pixels_per_cell: 1.5, memory_budget_mb: 1024, probe_pitch_mm: 0.005 },
            recorder: { auto_start: false },
            sources: { 'shutdown.board_ms': 'default' },
        };
        expect(is_server_settings(settings)).toBe(true);
        expect(is_server_settings({ ...settings, api: { allow_shutdown_endpoint: 0 } })).toBe(false);
        for (const board_ms of [-1, 0, 0.5, 2147483648]) {
            expect(is_server_settings({ ...settings, shutdown: { ...settings.shutdown, board_ms } })).toBe(false);
        }
    });
});
