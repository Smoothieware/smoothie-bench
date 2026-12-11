/** One card file captured when a board generation started. */
export interface CardFile {
    title: string;
    text: string;
}

/** The non-empty `config.ini` and `simulation.ini` texts of each captured generation. */
export function card_files(generations: ReadonlyArray<Record<string, unknown>>): CardFile[] {
    return generations.flatMap(generation => ([['config.ini', 'config_ini'], ['simulation.ini', 'simulation_ini']] as const)
        .flatMap(([file, key]) => {
            const text = generation[key];
            return typeof text === 'string' && text !== ''
                ? [{ title: `${file} of ${String(generation.board_id)}, generation ${String(generation.generation)}`, text }]
                : [];
        }));
}
