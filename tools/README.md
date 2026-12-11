# tools

## mock_server

A small Bun server that answers the machine builder's requests with synthetic data, for UI work without the Rust server.

    bun tools/mock_server/main.ts --port <free port>
    cd ui && BENCH_SERVER_URL=http://127.0.0.1:<that port> bunx vite

Flags: `--port` (0 picks one; the first output line names it), `--fixtures-dir`, `--latency-ms`, `--fail-rate`, `--seed`.
State, including `board0`'s `config.ini`, lives in memory only. Live updates (the WebSocket) are not mocked.

`fixtures/` is rewritten from a real server with an empty data directory:

    bun tools/mock_server/capture.ts --server http://127.0.0.1:<port>
