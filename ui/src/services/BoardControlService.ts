/** Characters the firmware acts on the moment they arrive: status, hold, resume, halt and stop-jog. */
const REALTIME = ['?', '!', '~', '\x18', '\x19'];

/**
 * A line gets its newline; a realtime character goes alone. A newline after one would queue an empty command, and
 * while a long command runs (a continuous jog) those fill the board's queue until it stops reading the stop.
 */
export function framed(line: string): string {
    return REALTIME.includes(line) || line.endsWith('\n') ? line : `${line}\n`;
}

/** One line-oriented connection to a board's own WebSocket (plan 20 decision 5: the bench stays out of the data path). */
export interface BoardConnection {
    /** Sends one command line. */
    send: (line: string) => void;
    /** Closes the connection. */
    close: () => void;
}

/** Callbacks of a connection. */
export interface BoardConnectionEvents {
    /** The socket opened. */
    on_open: () => void;
    /** Text received from the firmware. */
    on_text: (text: string) => void;
    /** The socket closed or failed. */
    on_close: (reason: string) => void;
}

/** The socket constructor, injectable for tests. */
export type BoardSocketFactory = (url: string) => WebSocket;

/** Opens the control socket of a board: the firmware serves `/command` on its WebSocket redirect port. */
export class BoardControlService {
    /** Creates the service. */
    public constructor(private readonly socket_factory: BoardSocketFactory = url => new WebSocket(url)) {}

    /** The `/command` URL for a redirect URL such as `http://127.0.0.1:9015`. */
    public static command_url(redirect_url: string): string {
        const url = new URL(redirect_url);
        url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
        url.pathname = '/command';
        return url.toString();
    }

    /** Connects to a board. */
    public connect(redirect_url: string, events: BoardConnectionEvents): BoardConnection {
        const socket = this.socket_factory(BoardControlService.command_url(redirect_url));
        socket.addEventListener('open', events.on_open);
        socket.addEventListener('message', message => { if (typeof message.data === 'string') events.on_text(message.data); });
        socket.addEventListener('close', () => events.on_close('closed'));
        socket.addEventListener('error', () => events.on_close('connection failed'));
        return { send: line => socket.send(framed(line)), close: () => socket.close() };
    }
}
