/** One line of a unified diff with what it is, for colouring. */
export interface DiffLine {
    kind: 'add' | 'remove' | 'header' | 'context';
    text: string;
}

/** Classifies the lines of a unified diff the server made. */
export function diff_lines(diff: string): DiffLine[] {
    return diff.replace(/\n$/, '').split('\n').map(text => {
        if (text.startsWith('+++') || text.startsWith('---') || text.startsWith('@@')) return { kind: 'header', text };
        if (text.startsWith('+')) return { kind: 'add', text };
        return { kind: text.startsWith('-') ? 'remove' : 'context', text };
    });
}
