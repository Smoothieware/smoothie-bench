/** One line of a comparison, in the terms both diff sources share. */
export interface ComparedLine {
    kind: 'same' | 'removed' | 'added' | 'header';
    text: string;
}

/** One screen row: what the old file shows beside what the new file shows. */
export interface DiffRow {
    left: ComparedLine | null;
    right: ComparedLine | null;
}

/** Puts each run of removed lines beside the run of added lines that replaces it. */
export function side_by_side(lines: readonly ComparedLine[]): DiffRow[] {
    const rows: DiffRow[] = [];
    let removed: ComparedLine[] = [];
    let added: ComparedLine[] = [];
    const flush = (): void => {
        for (let i = 0; i < Math.max(removed.length, added.length); i += 1) rows.push({ left: removed[i] ?? null, right: added[i] ?? null });
        removed = [];
        added = [];
    };
    for (const line of lines) {
        if (line.kind === 'removed') removed.push(line);
        else if (line.kind === 'added') added.push(line);
        else {
            flush();
            rows.push({ left: line, right: line });
        }
    }
    flush();
    return rows;
}
