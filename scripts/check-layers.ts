// External
import { $ } from 'bun';

interface CargoPackage { name: string; dependencies: { name: string; kind: string | null }[] }
interface CargoMetadata { packages: CargoPackage[] }

/** Allowed workspace dependencies per crate (spec 00 section 0.5 and spec 01 section 1.2). */
const ALLOWED: Record<string, string[]> = {
    bench_types: [],
    bench_testkit: ['bench_types', 'bench_wire'],
    bench_wire: ['bench_types'],
    bench_ingest: ['bench_wire', 'bench_types'],
    bench_fat32: ['bench_types'],
    bench_config: ['bench_types'],
    bench_design: ['bench_config', 'bench_types'],
    bench_boards: ['bench_fat32', 'bench_wire', 'bench_config', 'bench_types'],
    bench_fastboard: ['bench_wire', 'bench_config', 'bench_types'],
    bench_workshop: ['bench_types', 'bench_config'],
    bench_machine: ['bench_ingest', 'bench_config', 'bench_types'],
    bench_workpiece: ['bench_types'],
    bench_processes: ['bench_machine', 'bench_workpiece', 'bench_config', 'bench_types'],
    bench_render: ['bench_machine', 'bench_workpiece', 'bench_config', 'bench_types'],
    bench_server: ['bench_workshop', 'bench_boards', 'bench_config', 'bench_design', 'bench_wire', 'bench_types', 'bench_workpiece'],
    bench_simulator: ['bench_types', 'bench_wire', 'bench_ingest', 'bench_config', 'bench_machine', 'bench_processes', 'bench_workpiece'],
    bench_renderer: ['bench_render', 'bench_machine', 'bench_workpiece', 'bench_config', 'bench_wire', 'bench_types'],
    bench_firmware_parity: [],
    bench_cli: ['bench_workshop', 'bench_types', 'bench_wire', 'bench_ingest', 'bench_fat32', 'bench_config', 'bench_design', 'bench_boards', 'bench_machine', 'bench_workpiece', 'bench_processes', 'bench_render'],
    xtask: ['bench_config', 'bench_render', 'bench_types', 'bench_workpiece'],
};
const DEV_ONLY: string[] = ['bench_testkit'];

/** Reads `cargo metadata` and returns the list of violations. */
async function find_violations(): Promise<string[]> {
    const result = await $`cargo metadata --format-version 1 --no-deps`.nothrow().quiet();
    if (result.exitCode !== 0) {
        // Pass the code on (75 is an ni-build transport failure that check.sh retries).
        console.log(JSON.stringify({ type: 'error', message: `cargo metadata exited ${result.exitCode}`, stderr: result.stderr.toString().slice(-2000) }));
        process.exit(result.exitCode);
    }
    const text: string = result.stdout.toString();
    const metadata: CargoMetadata = JSON.parse(text.split('\n').filter((l: string) => l.startsWith('{"packages"')).join(''));
    const violations: string[] = [];
    for (const pkg of metadata.packages) {
        const allowed: string[] | undefined = ALLOWED[pkg.name];
        if (allowed === undefined) { violations.push(`unknown workspace crate ${pkg.name}`); continue; }
        for (const dep of pkg.dependencies) {
            if (!dep.name.startsWith('bench_') || dep.kind === 'dev') continue;
            if (DEV_ONLY.includes(dep.name)) { violations.push(`${pkg.name} may use ${dep.name} only as a dev-dependency`); continue; }
            if (!allowed.includes(dep.name)) violations.push(`${pkg.name} must not depend on ${dep.name}`);
        }
    }
    return violations;
}

const violations: string[] = await find_violations();
for (const line of violations) console.log(JSON.stringify({ type: 'error', message: line }));
console.log(JSON.stringify({ type: 'summary', ok: violations.length === 0, violations: violations.length }));
process.exit(violations.length === 0 ? 0 : 1);
