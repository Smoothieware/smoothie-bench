/** The mock's in-memory world and its answers. Everything is synthetic and nothing is written to disk. */
import { readdirSync, readFileSync } from 'node:fs';

/** A request being answered. */
export interface Context {
    method: string;
    /** Path below `/api/v1`. */
    path: string;
    headers: Headers;
    body: unknown;
    state: MockState;
}

/** Answers a request, or nothing when the path is not one of its own. */
export type Route = (context: Context) => Response | undefined;

/** A stored machine and its revision. */
export interface Machine {
    definition: Record<string, unknown>;
    revision: number;
}

/** Everything the mock remembers. */
export interface MockState {
    fixture: (name: string) => any;
    machines: Map<string, Machine>;
    config: { text: string; etag: string };
    is_restart_pending: boolean;
}

/** The state at start-up, read from the fixture folder. */
export function load_state(directory: string): MockState {
    const files = new Map(readdirSync(directory).filter(name => name.endsWith('.json'))
        .map(name => [name.slice(0, -5), readFileSync(`${directory}/${name}`, 'utf8')]));
    const fixture = (name: string): any => {
        const text = files.get(name);
        if (text === undefined) throw new Error(`missing fixture ${name}.json`);
        return JSON.parse(text);
    };
    const machines = new Map<string, Machine>(
        ['definition_cartesian_mill', 'definition_delta_spindle', 'definition_hybrid_extruder'].map(name => {
            const definition = fixture(name);
            return [definition.machine_id as string, { definition, revision: 1 }];
        }),
    );
    const { text, etag } = fixture('board0_config');
    return { fixture, machines, config: { text, etag }, is_restart_pending: false };
}

/** A JSON answer. */
export function json(body: unknown, status = 200, headers: Record<string, string> = {}): Response {
    return Response.json(body, { status, headers: { 'X-Bench-Api-Version': '1', ...headers } });
}

/** The server's error body. */
export function failure(status: number, code: string, message: string, details: unknown = null): Response {
    return json({ code, message, details, request_id: 'req_mock', docs: `/documentation/api/errors.md#${code}` }, status);
}
