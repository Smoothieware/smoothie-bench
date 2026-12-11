/** Machine definitions: reading, saving over a revision, kinematic trees. */
import { failure, json } from './state';
import type { Machine, Route } from './state';

const tagged = (machine: Machine): Response => json(machine.definition, 200, { ETag: `"rev-${machine.revision}"` });

/** The tree fixture of a kinematics type. */
const TREES: Record<string, string> = { cartesian: 'tree_cartesian_mill', delta: 'tree_delta_spindle', five_axis: 'tree_hybrid_extruder' };

export const definition_routes: Route = ({ method, path, headers, body, state }) => {
    const found = /^\/machines\/([^/]+)(\/kinematic_tree)?$/.exec(path);
    const id = found?.[1] ?? '';
    const machine = state.machines.get(id);
    if (!found || !machine) return undefined;
    if (found[2]) {
        const kind = (machine.definition.kinematics as { type: string }).type;
        return json(state.fixture(TREES[kind] ?? 'tree_cartesian_mill'));
    }
    if (method === 'GET') return tagged(machine);
    if (method !== 'PUT') return undefined;
    if (headers.get('If-Match') !== `"rev-${machine.revision}"`) {
        return failure(412, 'stale_revision', 'the machine was saved since', { current_revision: machine.revision });
    }
    const saved = { definition: body as Record<string, unknown>, revision: machine.revision + 1 };
    state.machines.set(id, saved);
    return tagged(saved);
};
