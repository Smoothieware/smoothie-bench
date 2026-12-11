/** One line of a comparison: kept, only on the left, or only on the right. */
export interface DiffLine {
    kind: 'same' | 'removed' | 'added';
    text: string;
}

/** Compares two texts line by line (longest common subsequence); meant for card files of a few thousand lines. */
export function line_diff(left: string, right: string): DiffLine[] {
    const a = left.split('\n');
    const b = right.split('\n');
    const width = b.length + 1;
    const common = new Uint32Array((a.length + 1) * width);
    for (let i = a.length - 1; i >= 0; i -= 1) {
        for (let j = b.length - 1; j >= 0; j -= 1) {
            common[i * width + j] = a[i] === b[j]
                ? common[(i + 1) * width + j + 1]! + 1 : Math.max(common[(i + 1) * width + j]!, common[i * width + j + 1]!);
        }
    }
    const result: DiffLine[] = [];
    let i = 0;
    let j = 0;
    while (i < a.length || j < b.length) {
        if (i < a.length && j < b.length && a[i] === b[j]) {
            result.push({ kind: 'same', text: a[i]! });
            i += 1;
            j += 1;
        } else if (i < a.length && (j >= b.length || common[(i + 1) * width + j]! >= common[i * width + j + 1]!)) {
            result.push({ kind: 'removed', text: a[i]! });
            i += 1;
        } else {
            result.push({ kind: 'added', text: b[j]! });
            j += 1;
        }
    }
    return result;
}
