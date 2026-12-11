/** The one Node API the golden-fixture tests use (Vitest runs in Node; the UI itself never imports it). */
declare module 'node:fs' {
    /** Reads a whole file (a path relative to the working directory). */
    export function readFileSync(path: string): Uint8Array;
}
