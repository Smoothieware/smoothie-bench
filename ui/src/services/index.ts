// External
import { inject } from 'vue';
import type { InjectionKey } from 'vue';

// Ours
import { ApiService } from './ApiService';
import type { FetchImpl } from './ApiService';
import { WebSocketService } from './WebSocketService';
import type { SocketFactory } from './WebSocketService';
import { WorkpieceService } from './WorkpieceService';
import { ResolutionService } from './ResolutionService';
import { DefinitionService } from './DefinitionService';
import { DesignService } from './DesignService';
import { DexieLibraryCache } from '../persistence/library_cache';
import type { LibraryCache } from '../persistence/library_cache';
import { DexieEditorStorage } from '../persistence/editor_storage';
import { BoardConfigService } from './BoardConfigService';
import { BoardService } from './BoardService';
import { SdCardService } from './SdCardService';
import { SystemService } from './SystemService';
import { RecordingService } from './RecordingService';
import { DexieTextDrafts } from '../persistence/text_drafts';
import type { TextDrafts } from '../persistence/text_drafts';
import { DexieProgramDrafts } from '../persistence/program_drafts';
import type { ProgramDrafts } from '../persistence/program_drafts';
import { DexieWorkshopDesktops } from '../persistence/workshop_desktop';
import type { WorkshopDesktops } from '../persistence/workshop_desktop';
import { LibraryService } from './LibraryService';
import { TransferService } from './TransferService';
import { BoardControlService } from './BoardControlService';
import { WorkshopService } from './WorkshopService';
import type { EditorStorage } from '../persistence/editor_storage';
import { SyncHeightfieldLoader, WorkerHeightfieldLoader } from './heightfields';
import type { HeightfieldLoader } from './heightfields';
import type { WorkerLike } from './heightfield_protocol';
import type { DiagnosticsService } from './diagnostics_service';

/** The service set the stores use; provided once by `main.ts` (tests provide fakes). */
export interface Services {
    /** HTTP API. */
    api: ApiService;
    /** The WebSocket. */
    ws: WebSocketService;
    /** Workpiece routes. */
    workpieces: WorkpieceService;
    /** Adaptive resolution and flow routes. */
    resolution: ResolutionService;
    /** Heightfield fetch and decode (worker or synchronous). */
    heightfields: HeightfieldLoader;
    /** Machine definitions and templates. */
    definitions: DefinitionService;
    /** Guided design and its saved advice. */
    design: DesignService;
    /** Last known machine list, for when the server cannot be reached. */
    library_cache: LibraryCache;
    /** Unsaved drafts and edit locks of the builder. */
    editor_storage: EditorStorage;
    /** Tools, materials, board pins and board config files. */
    library: LibraryService;
    /** Board card files, their check and proposed fixes. */
    board_config: BoardConfigService;
    /** The simulated boards. */
    boards: BoardService;
    /** Unsaved board file edits kept in the browser. */
    text_drafts: TextDrafts;
    /** Program documents of the workshop laptops, kept until they reach a card. */
    program_drafts: ProgramDrafts;
    /** Laptop desktops and recent lists kept in the browser. */
    workshop_desktops: WorkshopDesktops;
    /** The files on the boards' cards. */
    sd_cards: SdCardService;
    /** The bench's processes and first-run status. */
    system: SystemService;
    /** The recordings library and session recording. */
    recordings: RecordingService;
    /** Export, import and templates of machines. */
    transfer: TransferService;
    /** Workshops and the in-game shop catalogue. */
    workshop: WorkshopService;
    board_control: BoardControlService;
}

/** Construction options of `create_services`. */
export interface CreateServicesOptions {
    /** HTTP prefix, normally `/api/v1`. */
    base_url: string;
    /** Absolute WebSocket URL. */
    ws_url: string;
    /** `fetch`. */
    fetch_impl: FetchImpl;
    /** Socket constructor. */
    socket_factory: SocketFactory;
    /** Creates the heightfield worker; omitted or returning null means decode on the calling thread. */
    worker_factory?: () => WorkerLike | null;
    diagnostics?: DiagnosticsService;
}

/** Injection key of the service set. */
export const services_key: InjectionKey<Services> = Symbol('services');

/** Creates the real service set. */
export function create_services(options: CreateServicesOptions): Services {
    const api = new ApiService({ base_url: options.base_url, fetch_impl: options.fetch_impl, diagnostics: options.diagnostics });
    const worker = options.worker_factory?.() ?? null;
    return {
        api,
        ws: new WebSocketService({ url: options.ws_url, socket_factory: options.socket_factory, diagnostics: options.diagnostics }),
        workpieces: new WorkpieceService(api),
        resolution: new ResolutionService(api),
        definitions: new DefinitionService(api),
        design: new DesignService(api),
        library_cache: new DexieLibraryCache(),
        editor_storage: new DexieEditorStorage(),
        library: new LibraryService(api),
        board_config: new BoardConfigService(api),
        boards: new BoardService(api),
        sd_cards: new SdCardService(api),
        system: new SystemService(api),
        recordings: new RecordingService(api),
        text_drafts: new DexieTextDrafts(),
        program_drafts: new DexieProgramDrafts(),
        workshop_desktops: new DexieWorkshopDesktops(),
        transfer: new TransferService(api),
        workshop: new WorkshopService(api),
        board_control: new BoardControlService(),
        heightfields: worker === null ? new SyncHeightfieldLoader(api)
            : new WorkerHeightfieldLoader(worker, path => api.url_for(path), options.diagnostics),
    };
}

/** The WebSocket URL of `/api/v1/ws` on the page's own origin (`ws:` for `http:`, `wss:` for `https:`). */
export function ws_url_for(location: { protocol: string; host: string }, base_url: string): string {
    const scheme = location.protocol === 'https:' ? 'wss:' : 'ws:';
    return `${scheme}//${location.host}${base_url.replace(/\/$/, '')}/ws`;
}

/** The injected service set; throws only on a programming error (no provider). */
export function use_services(): Services {
    const services = inject(services_key, null);
    if (services === null) {
        throw new Error('services are not provided; main.ts provides them with services_key');
    }
    return services;
}
