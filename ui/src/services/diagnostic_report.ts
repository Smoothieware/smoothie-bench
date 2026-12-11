// Ours
import type { BoardView, SessionWarning } from '@shared-types/generated';
import type { DiagnosticsService } from './diagnostics_service';
import type { Services } from './index';

/** Collects current server readbacks and local diagnostics for a user-controlled copy. */
export async function collect_diagnostic_report(options: {
    services: Pick<Services, 'api' | 'boards' | 'system'>;
    diagnostics: DiagnosticsService;
    boards: readonly BoardView[];
    warnings: readonly SessionWarning[];
    signal: AbortSignal;
}): Promise<unknown> {
    const { api, system, boards } = options.services;
    const signal = options.signal;
    const [health, metrics, version, settings, firmware, firmware_logs] = await Promise.all([
        api.get_health(signal),
        api.get_metrics(signal),
        system.version(signal),
        system.server_settings(signal),
        boards.firmware(signal),
        Promise.all(options.boards.map(async board => ({
            board_id: board.definition.board_id,
            log: await boards.log(board.definition.board_id, { lines: 50, signal }),
        }))),
    ]);
    return {
        collected_at: new Date().toISOString(),
        health, metrics, version, settings, firmware, firmware_logs,
        warnings: options.warnings.slice(0, 50),
        client: options.diagnostics.snapshot(),
    };
}
