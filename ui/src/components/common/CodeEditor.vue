<template>
  <div ref="host" class="code" />
</template>

<script setup lang="ts">
// External
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { search, searchKeymap } from '@codemirror/search';
import { EditorState, StateEffect, StateField } from '@codemirror/state';
import { Decoration, EditorView, keymap, lineNumbers } from '@codemirror/view';
import type { DecorationSet } from '@codemirror/view';
import { onBeforeUnmount, onMounted, useTemplateRef, watch } from 'vue';

/** A text editor with line numbers, search and marked lines. */
const props = defineProps<{ text: string; label: string; marked_lines: readonly number[] }>();
const emit = defineEmits<{ change: [text: string]; save: [] }>();
const host = useTemplateRef<HTMLDivElement>('host');
const set_marks = StateEffect.define<readonly number[]>();
const mark = Decoration.line({ class: 'cm-marked-line' });
const marks = StateField.define<DecorationSet>({
    create: () => Decoration.none,
    update: (value, transaction) => {
        for (const effect of transaction.effects) {
            if (!effect.is(set_marks)) continue;
            const lines = [...new Set(effect.value)].filter(n => n >= 1 && n <= transaction.state.doc.lines).sort((a, b) => a - b);
            return Decoration.set(lines.map(n => mark.range(transaction.state.doc.line(n).from)));
        }
        return value.map(transaction.changes);
    },
    provide: field => EditorView.decorations.from(field),
});
let view: EditorView | null = null;

/** Puts the cursor on a line and shows it. */
function go_to(line: number): void {
    if (!view || line < 1 || line > view.state.doc.lines) return;
    const at = view.state.doc.line(line).from;
    view.dispatch({ selection: { anchor: at }, effects: EditorView.scrollIntoView(at, { y: 'center' }) });
    view.focus();
}

onMounted(() => {
    view = new EditorView({
        parent: host.value!,
        state: EditorState.create({
            doc: props.text,
            extensions: [
                lineNumbers(), history(), search(), marks,
                keymap.of([{ key: 'Mod-s', preventDefault: true, run: () => (emit('save'), true) }, ...searchKeymap, ...historyKeymap, ...defaultKeymap]),
                EditorView.contentAttributes.of({ 'aria-label': props.label }),
                EditorView.updateListener.of(update => {
                    if (update.docChanged) emit('change', update.state.doc.toString());
                }),
            ],
        }),
    });
    view.dispatch({ effects: set_marks.of(props.marked_lines) });
});
watch(() => props.text, text => {
    if (view && text !== view.state.doc.toString()) view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
});
watch(() => props.marked_lines, lines => view?.dispatch({ effects: set_marks.of(lines) }));
onBeforeUnmount(() => view?.destroy());
defineExpose({ go_to });
</script>

<style scoped>
.code { border: 1px solid var(--p-content-border-color); border-radius: 6px; }
.code :deep(.cm-editor) { height: 28rem; }
.code :deep(.cm-scroller) { overflow: auto; }
.code :deep(.cm-gutters) { background: var(--p-content-background); color: var(--p-text-muted-color); border: none; }
.code :deep(.cm-content) { caret-color: var(--p-text-color); }
.code :deep(.cm-marked-line) { background: color-mix(in srgb, var(--p-yellow-500) 18%, transparent); }
</style>
