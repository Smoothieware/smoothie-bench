/** The lines typed into the console, walked with Up and Down as in a terminal. */
export class ConsoleHistory {
    private readonly lines: string[] = [];
    private at = 0;

    /** Remembers a sent line and returns to the end. */
    public add(line: string): void {
        if (this.lines[this.lines.length - 1] !== line) this.lines.push(line);
        if (this.lines.length > 100) this.lines.shift();
        this.at = this.lines.length;
    }
    /** The earlier (-1) or later (1) line; the empty line past the newest. */
    public walk(step: 1 | -1): string {
        this.at = Math.max(0, Math.min(this.lines.length, this.at + step));
        return this.lines[this.at] ?? '';
    }
}

/** The console without the acknowledgements that drown everything else. */
export function without_acknowledgements(log: readonly string[]): string[] {
    return log.filter(line => !/^ok\b/i.test(line.trim()));
}
