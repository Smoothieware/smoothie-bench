// External
import type {
    BackupEntry, BoardFileView, BoardFileWritten, CompatibilityReport, FixApplied, FixPreview, GeneratedFile, ListPage,
} from '@shared-types/generated';

/** A plain object. */
function is_record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** A checker report. */
export function is_compatibility_report(value: unknown): value is CompatibilityReport {
    return is_record(value) && Array.isArray(value.boards) && Array.isArray(value.findings) && value.findings.every((item: unknown) =>
        is_record(item) && typeof item.finding_id === 'string' && typeof item.code === 'string' && Array.isArray(item.suggestions));
}

/** What applying a suggestion would change. */
export function is_fix_preview(value: unknown): value is FixPreview {
    if (!is_record(value)) return false;
    const proposal = value.config_proposal;
    return proposal === null || (is_record(proposal) && typeof proposal.file === 'string' && typeof proposal.unified_diff === 'string');
}

/** The result of applying a suggestion. */
export function is_fix_applied(value: unknown): value is FixApplied {
    return is_record(value) && Array.isArray(value.written) && typeof value.is_restart_required === 'boolean'
        && is_compatibility_report(value.report);
}

/** The card backups the bench made. */
export function is_backup_page(value: unknown): value is ListPage<BackupEntry> {
    return is_record(value) && Array.isArray(value.items)
        && value.items.every((item: unknown) => is_record(item) && typeof item.name === 'string' && typeof item.file === 'string');
}

/** A written card file. */
export function is_file_written(value: unknown): value is BoardFileWritten {
    return is_record(value) && typeof value.etag === 'string' && typeof value.is_restart_required === 'boolean';
}

/** A generated card file. */
export function is_generated_file(value: unknown): value is GeneratedFile {
    return is_record(value) && typeof value.text === 'string' && typeof value.unified_diff_against_current === 'string';
}

/** A card file with its state. */
export function is_card_file(value: unknown): value is BoardFileView {
    return is_record(value) && typeof value.text === 'string' && typeof value.etag === 'string' && Array.isArray(value.diagnostics);
}

/** An answer whose content is not read. */
export function is_anything(value: unknown): value is unknown {
    return value !== undefined;
}
