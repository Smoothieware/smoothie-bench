/** What a line of an ini file is. */
export type ConfigLineKind = 'section' | 'comment' | 'setting' | 'other';

/** One line of a card file, split for highlighting. */
export interface ConfigLine {
    number: number;
    text: string;
    kind: ConfigLineKind;
    /** The key of a setting with the `=` after it; empty otherwise. */
    key: string;
    /** The rest of the line, without a trailing comment. */
    value: string;
    /** A trailing comment, with its `#`. */
    comment: string;
}

/** Splits the text of a file into highlighted lines. */
export function config_lines(text: string): ConfigLine[] {
    return text.replace(/\n$/, '').split('\n').map((line, index) => {
        const row = (kind: ConfigLineKind, key: string, value: string, comment = ''): ConfigLine =>
            ({ number: index + 1, text: line, kind, key, value, comment });
        if (/^\s*[#;]/.test(line)) return row('comment', '', '', line);
        const hash = line.search(/\s#/);
        const body = hash === -1 ? line : line.slice(0, hash);
        const comment = hash === -1 ? '' : line.slice(hash);
        if (/^\s*\[[^\]]*\]\s*$/.test(body)) return row('section', '', body, comment);
        const equals = body.indexOf('=');
        if (equals === -1) return row('other', '', body, comment);
        return row('setting', body.slice(0, equals + 1), body.slice(equals + 1), comment);
    });
}

/** Numbers of the lines containing the query, ignoring case; none for an empty query. */
export function matching_lines(lines: readonly ConfigLine[], query: string): number[] {
    const wanted = query.trim().toLowerCase();
    return wanted === '' ? [] : lines.filter(line => line.text.toLowerCase().includes(wanted)).map(line => line.number);
}
