// External
import { describe, expect, it } from 'vitest';
import type { FirmwareLogLine, PortMap } from '@shared-types/generated';

// Ours
import { filtered_lines, has_log_restarted, is_trouble, LOG_LIMIT, merge_lines } from '../format/board_log';
import { is_loopback, with_host_port } from '../format/port_form';

/** SYNTHETIC log line. */
function line(seq: number, text = `line ${seq}`): FirmwareLogLine {
    return { seq, text, at: '2026-01-01T00:00:00Z', stream: 'stderr', is_truncated: false };
}

describe('board log and ports', () => {
    it('distinguishes a restarted sequence from duplicated and late lines', () => {
        const kept = [line(4), line(5), line(6)];
        expect(has_log_restarted(kept, [line(5), line(6)])).toBe(false);
        expect(has_log_restarted(kept, [line(2), line(3)])).toBe(false);
        expect(has_log_restarted(kept, [{ ...line(1), at: '2026-01-01T00:01:00Z' }])).toBe(true);
    });
    it('merges late and repeated lines in order and keeps the newest', () => {
        expect(merge_lines([line(2), line(3)], [line(1), line(3)]).map(item => item.seq)).toEqual([1, 2, 3]);
        expect(merge_lines([line(2), line(1)], [line(4), line(3)])).toEqual([1, 2, 3, 4].map(seq => line(seq)));
        expect(merge_lines([line(1)], [line(2), line(2, 'new')])).toEqual([line(1), line(2, 'new')]);
        const many = Array.from({ length: LOG_LIMIT + 5 }, (_, index) => line(index));
        expect(merge_lines([], many)).toHaveLength(LOG_LIMIT);
        expect(merge_lines([], many)[0]?.seq).toBe(5);
    });

    it('filters ignoring case and marks trouble', () => {
        expect(filtered_lines([line(1, 'Network up'), line(2, 'x')], 'network')).toHaveLength(1);
        expect(is_trouble('PANIC: stack')).toBe(true);
        expect(is_trouble('ready')).toBe(false);
    });

    it('tells loopback from the network and edits one port', () => {
        expect(['127.0.0.1', '::1', 'localhost', '127.1.2.3'].every(is_loopback)).toBe(true);
        expect(['0.0.0.0', '192.168.1.2', '127.example.org'].some(is_loopback)).toBe(false);
        const ports: PortMap = { bind: '127.0.0.1', redirects: [{ name: 'http', host_port: 1, guest_port: 80 }, { name: 'ws', host_port: 2, guest_port: 81 }] };
        expect(with_host_port(ports, 'ws', 9).redirects.map(item => item.host_port)).toEqual([1, 9]);
    });
});
