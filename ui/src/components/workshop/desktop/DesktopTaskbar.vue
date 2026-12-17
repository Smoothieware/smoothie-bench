<template>
  <footer class="taskbar" aria-label="Taskbar">
    <div class="taskbar__start-wrap">
      <button type="button" class="taskbar__start px-pixel-type" :class="{ 'taskbar__start--open': is_menu_open }" aria-haspopup="menu" :aria-expanded="is_menu_open" data-testid="taskbar-start" @click="is_menu_open = !is_menu_open">
        <PixelSprite :sprite="BENCH_LOGO" :scale="1" /><span>Bench</span>
      </button>
      <nav v-if="is_menu_open" class="taskbar__menu" role="menu" aria-label="Programs" data-testid="start-menu" @keydown.esc.stop="is_menu_open = false">
        <div class="taskbar__menu-side px-pixel-type" aria-hidden="true"><span>BenchOS</span></div>
        <ul class="taskbar__menu-list">
          <li v-for="entry in apps" :key="entry.id">
            <button type="button" role="menuitem" class="taskbar__menu-item" :data-testid="`start-${entry.id}`" @click="choose(entry.id, $event)">
              <PixelSprite :sprite="app_icon(entry.id)" :scale="2" /><span>{{ entry.title }}</span>
            </button>
          </li>
          <li class="taskbar__menu-rule" aria-hidden="true" />
          <li>
            <button type="button" role="menuitem" class="taskbar__menu-item" data-testid="start-close" @click="emit('close_lid')">
              <span class="taskbar__menu-blank" aria-hidden="true" /><span>Close the lid</span>
            </button>
          </li>
        </ul>
      </nav>
    </div>
    <button type="button" class="taskbar__task taskbar__task--desktop" :aria-pressed="focused === null" title="Show the desktop" data-testid="taskbar-desktop" @click="emit('show_desktop')">Desktop</button>
    <div class="taskbar__tasks">
      <button v-for="entry in windows" :key="entry.id" type="button" class="taskbar__task" :class="{ 'taskbar__task--on': focused === entry.id, 'taskbar__task--minimised': entry.is_minimised }" :aria-pressed="focused === entry.id" :data-testid="`task-${entry.id}`" @click="emit('task', entry.id, $event)">
        <PixelSprite :sprite="app_icon(entry.id)" :scale="1" /><span>{{ title_of(entry.id) }}</span>
      </button>
    </div>
    <div class="taskbar__tray">
      <span class="taskbar__tray-icons" aria-hidden="true"><PixelSprite :sprite="GLYPHS.network" /><PixelSprite :sprite="GLYPHS.speaker" /></span>
      <time class="taskbar__clock" data-testid="clock" :datetime="now.toISOString()">{{ clock }}</time>
    </div>
  </footer>
</template>

<script setup lang="ts">
// External
import { computed, ref } from 'vue';

// Ours
import PixelSprite from './PixelSprite.vue';
import { BENCH_LOGO, GLYPHS, app_icon } from '../../../workshop/pixel_art/desktop_icons';
import type { ComputerApp } from '../../../workshop/computer_apps';
import type { DesktopWindow } from '../../../workshop/desktop_windows';

/** Inputs. */
interface Props {
    apps: ComputerApp[];
    windows: DesktopWindow[];
    focused: string | null;
    now: Date;
}
const props = defineProps<Props>();
const emit = defineEmits<{
    /** Launch an app from the start menu. */
    open: [id: string, event: Event];
    /** A taskbar button was pressed: bring that window forward, or minimise it when it already is. */
    task: [id: string, event: Event];
    show_desktop: [];
    close_lid: [];
}>();

const is_menu_open = ref(false);
const clock = computed(() => props.now.toTimeString().slice(0, 5));

/** The title of an open window's app. */
function title_of(id: string): string { return props.apps.find(entry => entry.id === id)?.title ?? id; }
/** Launches an app and folds the menu away. */
function choose(id: string, event: Event): void { is_menu_open.value = false; emit('open', id, event); }

/** Lets the screen fold the menu away when the desktop is clicked. */
function close_menu(): boolean { const was_open = is_menu_open.value; is_menu_open.value = false; return was_open; }
defineExpose({ close_menu });
</script>

<style scoped>
.taskbar {
  position: relative;
  z-index: 10000;
  display: flex;
  align-items: center;
  gap: 0.3rem;
  height: 2.75rem;
  padding: 0.25rem;
  background: var(--px-face);
  border-top: var(--px) solid var(--px-hilite);
  box-shadow: inset 0 var(--px) 0 var(--px-face-raised);
}

.taskbar button {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  height: 100%;
  padding: 0 0.6rem;
  color: var(--px-text);
  font: inherit;
  background: var(--px-face-raised);
  border: var(--px) solid var(--px-ink);
  box-shadow: var(--px-bevel-out);
  white-space: nowrap;
}
.taskbar button:hover { background: var(--px-hilite); }
.taskbar button:active, .taskbar button[aria-pressed='true'], .taskbar__start--open {
  box-shadow: var(--px-bevel-in);
  background: var(--px-well);
}

.taskbar__start-wrap { position: relative; height: 100%; }
.taskbar .taskbar__start { font-family: var(--px-font-pixel); -webkit-font-smoothing: none; font-weight: 700; }
.taskbar__start span { letter-spacing: 0.02em; }

.taskbar__tasks { display: flex; gap: 0.3rem; flex: 1; min-width: 0; height: 100%; overflow: hidden; }
.taskbar__task { min-width: 0; max-width: 11rem; }
.taskbar__task span { overflow: hidden; text-overflow: ellipsis; }
.taskbar__task--minimised span { color: var(--px-text-dim); }
.taskbar__task--desktop { flex-shrink: 0; }

.taskbar__tray {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  height: 100%;
  padding: 0 0.75rem;
  box-shadow: var(--px-bevel-in);
  background: var(--px-well);
  border: var(--px) solid var(--px-ink);
}
.taskbar__tray-icons { display: flex; gap: 0.4rem; opacity: 0.85; }
.taskbar__clock { font-variant-numeric: tabular-nums; }

.taskbar__menu {
  position: absolute;
  left: 0;
  bottom: calc(100% + 0.35rem);
  display: flex;
  min-width: 15rem;
  background: var(--px-face);
  border: var(--px) solid var(--px-ink);
  box-shadow: var(--px-bevel-out), var(--px-drop);
  padding: var(--px);
  animation: menu-open 120ms steps(3, end);
}
.taskbar__menu-side {
  display: flex;
  align-items: flex-end;
  width: 1.9rem;
  background: linear-gradient(0deg, var(--px-teal-dark) 0 60%, var(--px-title-idle) 60%);
}
.taskbar__menu-side span { writing-mode: vertical-rl; transform: rotate(180deg); padding: 0.5rem 0.2rem; font-size: 1.25rem; font-weight: 700; color: var(--px-text); }
.taskbar__menu-list { list-style: none; margin: 0; padding: 0.2rem; flex: 1; display: grid; }
.taskbar .taskbar__menu-item { width: 100%; height: auto; padding: 0.25rem 0.5rem; gap: 0.6rem; background: transparent; border-color: transparent; box-shadow: none; }
.taskbar .taskbar__menu-item:hover, .taskbar .taskbar__menu-item:focus-visible { background: var(--px-teal-dark); border-color: var(--px-ink); }
.taskbar__menu-blank { width: 32px; height: 16px; }
.taskbar__menu-rule { height: 0; margin: 0.25rem 0.3rem; border-top: var(--px) solid var(--px-ink); border-bottom: var(--px) solid var(--px-hilite); }

@keyframes menu-open {
  from { clip-path: inset(100% 0 0 0); }
  to { clip-path: inset(0 0 0 0); }
}
</style>
