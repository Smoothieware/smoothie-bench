// Ours
import type { WorkpieceSummary } from '@shared-types/generated';
import type { Services } from '../services';
import { decode_material_ids } from '../services/inspection_guards';
import { create_part_inspection } from './use_part_inspection';
import type { Clock, InspectionPresentation, InspectionPort } from './use_part_inspection';

export type PartInspection = ReturnType<typeof create_part_inspection>;

/** The inspection port over the typed services (no component calls the API itself). */
export function inspection_port(services: Pick<Services, 'workpieces' | 'api'> & Partial<Pick<Services, 'ws'>>): InspectionPort {
    const { workpieces, api, ws } = services;
    return {
        listen: ws ? (session_id, receive, recover) => {
            const unsubscribe = ws.subscribe({ kind: 'warnings', session_id }, { on_warning: receive, on_gap: recover });
            const stop = ws.on_state(state => { if (state === 'open') recover(); });
            return () => { unsubscribe(); stop(); };
        } : undefined,
        section: (session, piece, request, signal) => workpieces.inspection_section(session, piece, request, signal),
        baseline: (session, piece, epoch, signal) => workpieces.inspection_baseline(session, piece, epoch, signal),
        trace: (session, piece, cursor, signal) => workpieces.inspection_trace(session, piece, cursor, signal),
        decode: decode_material_ids,
        warnings: (session, generation, from_index, signal) => api.get_warning_history({ session_id: session, generation, from_index, signal }),
    };
}

const AXIS_WORD = { x: 'X', y: 'Y', z: 'Z' } as const;

function mm3(value: number): string {
    return Math.abs(value) >= 1000 ? `${(value / 1000).toFixed(2)} cm³` : `${value.toFixed(1)} mm³`;
}

/**
 * The one line the close-up caption shows for the inspection: problems first, then the section label with its
 * sample spacing, then the run statistics while the trace is out. `null` when no inspection tool is in use.
 */
export function inspection_readout(state: InspectionPresentation, piece: WorkpieceSummary): string | null {
    const parts: string[] = [];
    if (state.problem) parts.push(state.problem);
    if (state.comparing) parts.push(state.baseline_problem ?? (state.baseline ? 'Starting stock · sampled changes: copper removed, blue added, violet changed' : 'Loading the starting stock'));
    const image = state.section_image;
    if (state.section) {
        const earlier = image && image.section.version !== piece.version ? ' · earlier surface' : '';
        const label = image ? `${image.section.coordinate_mm.toFixed(2)} mm · samples every ${Number(image.section.spacing_mm.toPrecision(3))} mm${image.section.quality === 'preview' ? ' (preview)' : ''}${earlier}` : 'reading…';
        parts.push(`Section ${AXIS_WORD[state.section.axis]} ${label}`);
    }
    if (state.trace) {
        const totals = state.totals;
        const elapsed = totals ? `${(totals.elapsed_us / 1e6).toFixed(1)} s` : '…';
        const travel = totals ? `${totals.total_tip_mm.toFixed(1)} mm` : '…';
        const added = piece.added_mm3 ?? null;
        parts.push(`Time ${elapsed} · travel ${travel} · removed ${mm3(piece.removed_mm3)} · added ${added === null ? 'not recorded' : mm3(added)} · now ${mm3(piece.volume_mm3)}`);
        if (state.trace_gap) parts.push(state.trace_gap);
    }
    if (state.collisions.length > 0 && (state.trace || state.section)) {
        const marked = state.collisions.filter(marker => marker.evidence.part_position_mm !== null);
        if (marked.length) parts.push(`${marked.length} collision${marked.length === 1 ? '' : 's'} marked`);
        const text_only = [...state.collisions].reverse().find(marker => marker.evidence.part_position_mm === null);
        const description = text_only && collision_text(state, text_only.warning_id);
        if (description) parts.push(description);
    }
    return parts.length > 0 ? parts.join(' · ') : null;
}

/** Text for a collision ring under the pointer: tool, body, time and what the position means. */
export function collision_text(state: InspectionPresentation, warning_id: string): string | null {
    const marker = state.collisions.find(item => item.warning_id === warning_id);
    if (!marker) return null;
    const { evidence } = marker;
    const where = evidence.location === 'contact' ? 'contact point' : 'tool position at detection';
    const at = evidence.part_position_mm?.map(value => value.toFixed(2)).join(', ') ?? 'unknown';
    return `${evidence.tool_id} ${evidence.tool_part} hit ${evidence.body} at ${(marker.sim_time_us / 1e6).toFixed(2)} s · ${where} (${at}) mm · ${marker.message}`;
}

/** One controller per close-up; it publishes into `show` and is disposed with the live stock. */
export function room_inspection(services: Pick<Services, 'workpieces' | 'api'> & Partial<Pick<Services, 'ws'>>, show: (state: InspectionPresentation) => void, clock?: Clock): PartInspection {
    return create_part_inspection(inspection_port(services), show, clock);
}
