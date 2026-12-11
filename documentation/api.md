# HTTP API

The server answers under `/api/v1`. `GET /api/v1/openapi.json` returns an OpenAPI 3.1 document that lists every route with its methods and path parameters. It is built from the server's route table, so it always matches the running server. It also carries the JSON schemas of every contract (`components.schemas`, generated from `shared-types/`), and the request body, query and response schema of every route whose handler has a typed body. Routes that answer with free-form JSON keep a generic response description. After a contract changes, run `python3 tools/openapi_schemas.py` to refresh `crates/bench_server/src/http/openapi_schemas.json`.

Every response carries `x-bench-api-version` and `x-request-id`. Errors have a stable `code`, a `message` and a `detail`.

## Settings changeable at run time

`PATCH /api/v1/settings` (merge patch) accepts `session.on_board_restart`, `session.strict_compatibility`, `recorder.auto_start`, `workpiece.default_pitch_mm` and the resolution defaults `resolution.default_mode` (`optimized` or `full`), `resolution.target_pixels_per_cell` (0.25 to 16), `resolution.memory_budget_mb` (0 or at least 64) and `resolution.probe_pitch_mm`; a resolution change reaches running sessions at once. The pace keys `pace.window_us` (250 to 1000000), `pace.probe_window_us` (at most the window), `pace.is_auto_resume`, `pace.lag_engage_us` and `pace.lag_release_us` (release below engage, engage below 500000) are accepted too and also take effect at once. The marks `pace.queue_engage` and `pace.queue_release` of the specification are fixed (50 % and 25 %) and not settable (0.01 to 1.0 mm, the pitch of a workpiece created without one). Other keys answer `422`.
