#!/usr/bin/env bun
/**
 * Checks the relative links of the public markdown files (README.md, NOTICE.md, CHANGELOG.md, documentation/):
 * the target file exists and, for `#anchor`, the heading exists. External URLs are not fetched.
 * Usage: bun scripts/check-links.ts [--root <folder>]. Prints JSONL; exit 1 on a broken link.
 */
// External
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';

/** Markdown text without fenced and inline code, which hold no links. */
function without_code(text: string): string {
    return text.replace(/^(```|~~~)[\s\S]*?^\1[^\n]*$/gm, '').replace(/`[^`\n]*`/g, '');
}

/** Anchors of the headings of a markdown file, the way GitHub names them. */
export function anchors_of(text: string): Set<string> {
    const seen = new Map<string, number>();
    const anchors = new Set<string>();
    for (const [, title] of text.replace(/^(```|~~~)[\s\S]*?^\1[^\n]*$/gm, '').matchAll(/^#{1,6}\s+(.+?)\s*$/gm)) {
        const slug = title!.toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, '').replace(/\s/g, '-');
        const count = seen.get(slug) ?? 0;
        seen.set(slug, count + 1);
        anchors.add(count === 0 ? slug : `${slug}-${count}`);
    }
    return anchors;
}

/** The broken links of one file, as human-readable reasons. */
export function broken_links(file: string, root: string): { link: string; reason: string }[] {
    const text = readFileSync(file, 'utf8');
    const broken: { link: string; reason: string }[] = [];
    for (const match of without_code(text).matchAll(/\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)/g)) {
        const link = match[1]!;
        if (/^[a-z][a-z0-9+.-]*:/i.test(link)) continue;
        const [path = '', anchor] = link.split('#');
        const target = path === '' ? file : resolve(dirname(file), decodeURIComponent(path));
        if (relative(root, target).startsWith('..')) broken.push({ link, reason: 'points outside the repository' });
        else if (!existsSync(target)) broken.push({ link, reason: 'no such file' });
        else if (relative(root, target).startsWith('docs/')) broken.push({ link, reason: 'points into the internal docs folder' });
        else if (anchor !== undefined && target.endsWith('.md') && !anchors_of(readFileSync(target, 'utf8')).has(anchor)) {
            broken.push({ link, reason: 'no such heading' });
        }
    }
    return broken;
}

/** Every markdown file below a folder. */
function markdown_files(folder: string): string[] {
    return readdirSync(folder).flatMap(name => {
        const path = join(folder, name);
        if (statSync(path).isDirectory()) return markdown_files(path);
        return name.endsWith('.md') ? [path] : [];
    });
}

if (import.meta.main) {
    const flag = process.argv.indexOf('--root');
    const root = resolve(flag === -1 ? join(import.meta.dir, '..') : process.argv[flag + 1] ?? '.');
    const files = [
        ...['README.md', 'NOTICE.md', 'CHANGELOG.md'].map(name => join(root, name)).filter(path => existsSync(path)),
        ...(existsSync(join(root, 'documentation')) ? markdown_files(join(root, 'documentation')) : []),
    ];
    let count = 0;
    for (const file of files) {
        for (const found of broken_links(file, root)) {
            count += 1;
            console.log(JSON.stringify({ type: 'error', file: relative(root, file), ...found }));
        }
    }
    console.log(JSON.stringify({ type: 'summary', files: files.length, broken: count, ok: count === 0 }));
    process.exit(count === 0 ? 0 : 1);
}
