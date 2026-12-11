// External
import { describe, expect, it } from 'vitest';

// Ours
import { card_files } from '../format/recording_files';
import { duration_text, recording_flags, size_text, upload_name } from '../format/recording_row';
import { is_recording_page, is_session_recording } from '../services/recording_guards';

describe('recording rows', () => {
    it('formats simulated time', () => {
        expect(duration_text(0)).toBe('0:00:00.0');
        expect(duration_text(3_918_000)).toBe('0:00:03.9');
        expect(duration_text(3_723_950_000)).toBe('1:02:04.0');
    });

    it('shows small files in KiB', () => {
        expect(size_text(19_030)).toBe('18.6 KiB');
        expect(size_text(3 * 1024 * 1024)).toBe('3.0 MiB');
    });

    it('names what is wrong', () => {
        expect(recording_flags({ is_truncated: false, is_lossy: false })).toBe('');
        expect(recording_flags({ is_truncated: true, is_lossy: true })).toBe('cut short, entries dropped');
    });

    it('turns a file name into an allowed recording name', () => {
        expect(upload_name('My cut (2).sbrec')).toBe('My_cut_2_');
        expect(upload_name('..hidden.sbrec.zst')).toBe('hidden');
        expect(upload_name('.sbrec')).toBe('upload');
    });

    it('lists only the captured files that have text', () => {
        const files = card_files([{ board_id: 'board0', generation: 1, config_ini: 'a = 1', simulation_ini: '' }]);
        expect(files).toEqual([{ title: 'config.ini of board0, generation 1', text: 'a = 1' }]);
    });

    it('refuses bodies of another shape', () => {
        expect(is_recording_page({ items: [{ id: 'a' }] })).toBe(false);
        expect(is_recording_page({ items: [] })).toBe(true);
        expect(is_session_recording({ is_active: false, status: null })).toBe(true);
        expect(is_session_recording({})).toBe(false);
    });
});
