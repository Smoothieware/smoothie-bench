declare module 'node:child_process' {
    export function spawn(command: string, args: string[]): {
        pid?: number;
        kill: () => boolean;
        stdout: { on: (event: 'data', listener: (chunk: { toString: () => string }) => void) => void };
        on: (event: 'error' | 'exit', listener: (value: unknown) => void) => void;
    };
}
