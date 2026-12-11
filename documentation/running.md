# Running the bench with its UI

The main process serves the built UI and the API on one port.

```
cd ui && bun run build          # produces ui/dist
smoothie-bench --port 9000 --data-dir ~/bench-data --ui-dir ui/dist
```

Then open `http://127.0.0.1:9000/`. Without `--ui-dir` the server uses `ui/dist` in the working directory or a `ui/` folder next to the executable when it holds an `index.html`; `--no-ui` serves the API only. Paths under `/api` always answer with the JSON error body, and a path without a file extension that matches no file returns `index.html`, so reloading a client-side route works.

Checked 2026-12-07 with the release binary built on ni-vm, an isolated data folder and a random port: `/` returned the UI page, a client route returned the same page, an asset file returned `text/javascript`, and `/api/v1/version` answered. Headless Chrome then loaded `/` (redirected to the first-run page `/welcome`) and `/boards` with the app shell, title and no console errors, in 3 of 4 runs; the first run showed a bare "not found" page with a 404 and its cause was not found (later identical runs were clean).
