/** Lists, libraries and the whole-definition check. */
import { report_of } from './routes_board_files';
import { json } from './state';
import type { Route } from './state';

/** Paths answered by a fixture as it is. */
const FIXED: Record<string, string> = {
    '/health': 'health', '/machines': 'machines', '/sessions': 'sessions', '/machines/templates': 'templates',
    '/machines/schema': 'schema', '/machines/pin_catalog': 'pin_catalog', '/tools': 'tools', '/materials': 'materials',
};

export const machine_routes: Route = ({ method, path, body, state }) => {
    if (method === 'GET' && path === '/machines') {
        // Only machines the mock can open are listed.
        const list = state.fixture('machines');
        return json({ ...list, items: list.items.filter((item: { id: string }) => state.machines.has(item.id)) });
    }
    const fixed = FIXED[path];
    if (method === 'GET' && fixed) return json(state.fixture(fixed));
    if (method === 'POST' && path === '/machines/validate') {
        return json({ errors: [], warnings: [], compatibility: report_of(state, body) });
    }
    return undefined;
};
