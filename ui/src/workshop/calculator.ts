// Ours
/** Evaluates a plain arithmetic line (numbers, + - * / ^ %, brackets, pi, a few functions) without running any script. */
export function calculate(source: string): number | string {
    const tokens = source.toLowerCase().match(/\d+\.?\d*(?:e[+-]?\d+)?|\.\d+|[a-z]+|[-+*/^%(),]|\S/g) ?? [];
    let at = 0;
    const FUNCTIONS: Record<string, (x: number) => number> = {
        sqrt: Math.sqrt, sin: x => Math.sin((x * Math.PI) / 180), cos: x => Math.cos((x * Math.PI) / 180),
        tan: x => Math.tan((x * Math.PI) / 180), abs: Math.abs, round: Math.round,
    };
    const fail = (message: string): never => { throw new Error(message); };
    const next = (): string | undefined => tokens[at++];
    const peek = (): string | undefined => tokens[at];
    function primary(): number {
        const token = next();
        if (token === undefined) return fail('The line ends too soon.');
        if (token === '(') { const value = sum(); if (next() !== ')') fail('A bracket is not closed.'); return value; }
        if (token === '-') return -power();
        if (token === '+') return power();
        if (/^[\d.]/.test(token)) return Number(token);
        if (token === 'pi') return Math.PI;
        const fn = FUNCTIONS[token];
        if (fn !== undefined) {
            if (next() !== '(') fail(`${token} needs a bracket.`);
            const value = sum();
            if (next() !== ')') fail('A bracket is not closed.');
            return fn(value);
        }
        return fail(`"${token}" is not understood.`);
    }
    function power(): number {
        const base = primary();
        if (peek() === '^') { next(); return base ** power(); }
        return base;
    }
    function product(): number {
        let value = power();
        while (peek() === '*' || peek() === '/' || peek() === '%') {
            const op = next();
            const right = power();
            if (op === '*') value *= right;
            else if (right === 0) fail('Dividing by zero.');
            else value = op === '/' ? value / right : value % right;
        }
        return value;
    }
    function sum(): number {
        let value = product();
        while (peek() === '+' || peek() === '-') value = next() === '+' ? value + product() : value - product();
        return value;
    }
    try {
        if (tokens.length === 0) return 'Type a sum.';
        const value = sum();
        if (at < tokens.length) fail(`"${tokens[at]}" is not understood.`);
        return Number.isFinite(value) ? Number(value.toPrecision(12)) : 'The result is too large.';
    } catch (error) {
        return error instanceof Error ? error.message : 'Cannot calculate that.';
    }
}
