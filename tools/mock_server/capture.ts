/**
 * Rewrites `fixtures/` from a running smoothie-bench server, so the mock answers with the real contract shapes.
 * Usage: bun capture.ts --server http://127.0.0.1:<port> (the server must have an empty data directory).
 * All captured data is synthetic: it comes from the built-in templates.
 */
import { parseArgs } from 'node:util';

const { values } = parseArgs({ options: { server: { type: 'string' } } });
if (!values.server) throw new Error('--server is required');
const base = `${values.server}/api/v1`;

async function call(path: string, body?: unknown, method = body === undefined ? 'GET' : 'POST'): Promise<unknown> {
    const response = await fetch(`${base}${path}`, { method, headers: { 'content-type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });
    const answer: unknown = await response.json();
    if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${JSON.stringify(answer)}`);
    return answer;
}

async function save(name: string, value: unknown): Promise<void> {
    const path = `${import.meta.dir}/fixtures/${name}.json`;
    await Bun.write(path, `${JSON.stringify(value, null, 1)}\n`);
    console.log(JSON.stringify({ type: 'artifact', path }));
}

const machines: [string, string, string][] = [
    ['mill_3axis_300', 'mill_3axis_300', 'definition_cartesian_mill'],
    ['delta_spindle', 'delta_spindle', 'definition_delta_spindle'],
    ['hybrid_mill_extruder', 'hybrid_mill_extruder', 'definition_hybrid_extruder'],
];
for (const [template_id, id, file] of machines) {
    await call('/machines/from_template', { template_id, name: id, create_board: id === 'mill_3axis_300' });
    const definition = await call(`/machines/${id}`);
    await save(file, definition);
    await save(file.replace('definition', 'tree'), await call(`/machines/${id}/kinematic_tree`));
}
for (const [path, name] of [['/health', 'health'], ['/machines/templates', 'templates'], ['/machines/schema', 'schema'], ['/tools', 'tools'], ['/materials', 'materials'], ['/boards', 'boards'], ['/machines/pin_catalog?board_id=board0', 'pin_catalog'], ['/boards/board0/config', 'board0_config'], ['/boards/board0/declarations', 'declarations'], ['/boards/board0/compatibility', 'compatibility_clean']] as const) {
    await save(name, await call(path));
}
const clean = await call('/machines/mill_3axis_300') as { peripherals: unknown[] };
await save('validation_clean', await call('/machines/validate?board_id=board0', clean));
// A real laser block from the laser template, moved onto the mill's head with a free PWM pin.
const source = await call('/machines/from_template', { template_id: 'laser_corexy_400', name: 'laser_source', create_board: false }) as { machine_id: string };
const { peripherals } = await call(`/machines/${source.machine_id}`) as { peripherals: { type: string; power_source?: { pwm: { pin: string } } }[] };
const laser = structuredClone(peripherals.find(item => item.type === 'laser'));
if (!laser?.power_source) throw new Error('the laser template has no laser');
laser.power_source.pwm.pin = 'PWM2_1';
const stored = await fetch(`${base}/machines/mill_3axis_300`);
const mill = await stored.json() as { peripherals: { type: string; attached_to?: string; tool_mount?: string }[] };
const spindle = mill.peripherals.find(item => item.type === 'spindle');
mill.peripherals.push(Object.assign(laser, { attached_to: spindle?.attached_to, tool_mount: spindle?.tool_mount }));
const saved = await fetch(`${base}/machines/mill_3axis_300`, { method: 'PUT', headers: { 'content-type': 'application/json', 'if-match': stored.headers.get('etag') ?? '' }, body: JSON.stringify(mill) });
if (!saved.ok) throw new Error(`save laser: ${saved.status} ${await saved.text()}`);
await save('definition_cartesian_mill_laser', await call('/machines/mill_3axis_300'));
const report = await call('/boards/board0/compatibility') as { findings: { code: string; finding_id: string }[]; definition_revision: number };
await save('check_missing_laser_module', report);
const finding = report.findings.find(item => item.code === 'CFG_E001');
if (!finding) throw new Error('no CFG_E001 finding');
const request = { finding_id: finding.finding_id, suggestion_index: 0, base_definition_revision: report.definition_revision };
const preview = await call('/boards/board0/compatibility/preview_fix', request) as Record<string, unknown>;
await save('preview_laser', preview);
await save('fix_request', request);
await save('machines', await call('/machines'));
await save('sessions', await call('/sessions'));
await save('apply_laser_result', await call('/boards/board0/compatibility/apply_fix', { ...request, base_config_etag: (preview.config_proposal as { base_etag: string }).base_etag }));
await save('board0_config_with_laser', await call('/boards/board0/config'));
