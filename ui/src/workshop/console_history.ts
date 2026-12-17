/** What is in the entry field: the text and where the caret stands. */
export interface ConsoleEntry { text: string; caret: number }

/** Lines kept per board. */
const KEPT_LINES = 100;

/** The lines typed into the console, walked with Up and Down as in a terminal. The unfinished line waits past the newest. */
export class ConsoleHistory {
    /** The line left in the field when the console closed. A board's restart rebuilds the console, not what was typed. */
    public left = '';
    private readonly lines: string[] = [];
    private at = 0;
    private unfinished: ConsoleEntry | null = null;

    /** Remembers an accepted line and returns to the end. */
    public add(line: string): void {
        if (this.lines[this.lines.length - 1] !== line) this.lines.push(line);
        if (this.lines.length > KEPT_LINES) this.lines.shift();
        this.at = this.lines.length;
        this.unfinished = null;
    }
    /** The earlier (-1) or later (1) entry for the field, given what is in it now. Null when there is nowhere to go. */
    public walk(step: 1 | -1, now: ConsoleEntry): ConsoleEntry | null {
        const next = this.at + step;
        if (next < 0 || next > this.lines.length) return null;
        if (this.at === this.lines.length) this.unfinished = { ...now };
        this.at = next;
        return next === this.lines.length ? this.restored() : this.entry(next);
    }
    /** Leaves the walk and gives the unfinished line back; null when not walking. */
    public leave(): ConsoleEntry | null {
        if (this.at === this.lines.length) return null;
        this.at = this.lines.length;
        return this.restored();
    }
    /** The unfinished line as it was. */
    private restored(): ConsoleEntry {
        const entry = this.unfinished ?? { text: '', caret: 0 };
        this.unfinished = null;
        return entry;
    }
    /** A remembered line, with the caret at its end. */
    private entry(index: number): ConsoleEntry {
        const text = this.lines[index] ?? '';
        return { text, caret: text.length };
    }
}

const histories = new Map<string, ConsoleHistory>();

/** The history of one board, shared by every console of this tab. It is never stored. */
export function console_history_of(board_id: string): ConsoleHistory {
    const known = histories.get(board_id);
    if (known !== undefined) return known;
    const created = new ConsoleHistory();
    histories.set(board_id, created);
    return created;
}

/** Whether a console line is a bare acknowledgement. */
export function is_acknowledgement(line: string): boolean { return /^ok\b/i.test(line.trim()); }

/** The console without the acknowledgements that drown everything else. */
export function without_acknowledgements(log: readonly string[]): string[] {
    return log.filter(line => !is_acknowledgement(line));
}
