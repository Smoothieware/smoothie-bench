/** One board, `board0`: its card file, the compatibility check and its fixes. */
import { failure, json } from './state';
import type { MockState, Route } from './state';

/** Whether `config.ini` enables a module. */
export function is_enabled(text: string, module: string): boolean {
    const section = text.split(/^(?=\[)/m).find(part => part.startsWith(`[${module}]`)) ?? '';
    return /^enable\s*=\s*true\b/m.test(section);
}

/** The report for a definition against the card as it is now. */
export function report_of(state: MockState, definition: unknown): any {
    const peripherals = (definition as { peripherals?: { type: string }[] } | null)?.peripherals ?? [];
    const is_missing = peripherals.some(item => item.type === 'laser') && !is_enabled(state.config.text, 'laser');
    const report = state.fixture(is_missing ? 'check_missing_laser_module' : 'compatibility_clean');
    report.boards[0].config_hash = state.config.etag.replace('sha256:', '');
    report.boards[0].restart_pending = state.is_restart_pending;
    return report;
}

export const board_routes: Route = ({ method, path, body, state }) => {
    if (path === '/boards') return json(state.fixture('boards'));
    if (!path.startsWith('/boards/board0/')) return undefined;
    const route = `${method} ${path.slice('/boards/board0/'.length)}`;
    const stored = [...state.machines.values()][0]?.definition;
    switch (route) {
        case 'GET config':
            return json({ ...state.fixture('board0_config'), ...state.config, size_bytes: state.config.text.length });
        case 'GET declarations':
            return json(state.fixture('declarations'));
        case 'GET compatibility':
            return json(report_of(state, stored));
        case 'POST compatibility/check':
            return json(report_of(state, (body as { definition: unknown }).definition));
        case 'POST compatibility/preview_fix':
            return json(state.fixture('preview_laser'));
        case 'POST compatibility/apply_fix': {
            if ((body as { base_config_etag: string | null }).base_config_etag !== state.config.etag) {
                return failure(412, 'stale_config', 'config.ini changed on disk', { current_etag: state.config.etag });
            }
            const { text, etag } = state.fixture('board0_config_with_laser');
            state.config = { text, etag };
            state.is_restart_pending = true;
            const applied = state.fixture('apply_laser_result');
            return json({ ...applied, is_restart_required: true, report: report_of(state, stored) });
        }
        case 'POST restart':
            state.is_restart_pending = false;
            return json({ accepted: true }, 202);
        default:
            return undefined;
    }
};
