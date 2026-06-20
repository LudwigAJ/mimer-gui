# Mimer

Mimer is an early Rust `egui`/`eframe` GUI scaffold for a dense ETF and portfolio workstation.

The current app is mock-only. It is structured so the mock provider can later be replaced with a REST-backed provider without pushing API details into page rendering code.

## Run

```bash
cargo run
```

Useful development checks:

```bash
cargo fmt
cargo check
cargo clippy
cargo test
```

## Local Storage

Mimer now creates a per-OS app data root and a versioned storage folder:

- Windows: `%APPDATA%/Mimer/v0.1.0/`
- macOS: `~/Library/Application Support/Mimer/v0.1.0/`
- Linux: `$XDG_DATA_HOME/Mimer/v0.1.0/`, falling back to `~/.local/share/Mimer/v0.1.0/`

The app creates directories eagerly and creates `manifest.json` on first launch. Other files are written when needed:

```text
Mimer/
  v0.1.0/
    manifest.json
    config/
      settings.json
      ui_state.json
    cache/
      cache_manifest.json
      charts/
      documents/
      api/
    data/
      local_overrides.json
      saved_views.json
      watchlists.json
    exports/
    logs/
    tmp/
```

Current storage format is JSON for manifest, settings, UI state, and small mock/local metadata. SQLite is deferred: the code has cache policy types and a `LocalCache` trait so structured backend caches can later move to SQLite, while large document/PDF payloads should remain filesystem blobs. Cache can be rebuilt; local user data such as overrides, watchlists, saved views, and future baskets must be protected.

Cache policy is modeled by cache kind. Dashboard/search caches are short-lived; fund detail and time series are medium-lived; source capabilities are long-lived; documents are long-lived and should later invalidate by content hash; derived analytics invalidate when inputs, overrides, source policy, or app/schema version changes. Manual overrides are replayed into effective data and are not erased by cache refresh.

Version migration is explicit. Future versions use sibling folders such as `v0.1.0/` and `v0.2.0/`; the migration model can discover previous versions, plan safe config/user-data copy-forward, and rebuild cache rather than blindly copying incompatible cached backend data.

## Current GUI

- Native title includes app version and mock status, for example `Mimer - v0.1.0-alpha (mock)`.
- Desktop-style menu bar: Workspace, Instruments, Portfolio, Analytics, Curves, Data, Jobs, View, Help.
- Nav/command row: compact Back/Forward/Home, a roomy command/search field, Go, Refresh, and focused keyboard tips.
- Status bar: workspace, mode, data/API status, base currency, last refresh, running jobs, source policy, zoom, storage status, command-history count, and latest feedback.
- Persistent context strip: breadcrumbs, active subject, compact selected subject, page, and clear selection. Full selected-subject details live in hover text and the inspector.
- Optional module rail, right inspector, context strip, and bottom status bar.
- Left navigation: Portfolio, ETFs, Hierarchy, Fund Detail, Charts, Add Instrument, Dividends, Holdings, Exposure, Alerts, Documents, Jobs, Analytics, Curves, Compare, Spreads, Changes, Search, Settings. Document Viewer is a drilldown page opened from rows, commands, or navigation history.
- Central pages: table-first ETF/portfolio dashboard views with mock positions, funds, distributions, holdings, exposure, alerts, documents, jobs, and compute diagnostics.
- Search page: mock/local search across portfolios, funds, listings, holdings, documents, and jobs with debounced query updates, type/source filters, a results table, preview inspector, double-click open, context-menu Open/Make Active/Plot/Copy/Show Source, and backend-ready result models.
- Command box: supports examples like `VUSA`, `/ VUSA`, `search VUSA`, `find VUSA`, `select JEPG`, `goto jobs`, `plot portfolio`, `plot active`, `plot selected`, `plot VUSA`, `plot nav vs price VUSA`, `plot VUSA vs ISF`, `overlay ISF`, `clear overlays`, `spread VUSA JEPG`, `VUSA - JEPG`, `plot spread VUSA JEPG`, `compare VUSA ISF`, `open active`, `copy active`, `copy selected`, `source`, `sources`, `zoom in`, `zoom out`, `zoom reset`, `open document`, `show overrides`, `clear override`, `clear overrides`, `diagnostics`, `back`, `forward`, `home`, `refresh`, `legend`, and `toggle inspector`.
- Command history is session-local. Execute with Enter, then recall previous commands with Up/Down while the command field is focused.
- Help and no-match feedback show compact suggestions, including right-click row menus, double-click opening, sorting, source selection/fallback, overlays, Back/Forward/Home, and document viewer behavior.

## Keyboard Workflow

- `Ctrl/Cmd+K`: focus command/search.
- `Ctrl/Cmd+F`: open the Search workspace and focus its query.
- `Esc`: clear command text or dismiss transient help/legend windows.
- `F5` or `Ctrl/Cmd+R`: reload the local mock snapshot and update last-refresh feedback.
- `Ctrl/Cmd+C`: copy the selected row/cell/subject payload, falling back to the active subject.
- `Ctrl/Cmd++`, `Ctrl/Cmd+=`, `Ctrl/Cmd+-`, `Ctrl/Cmd+0`: zoom in, zoom out, and reset application zoom.
- `Ctrl/Cmd+1`: Portfolio.
- `Ctrl/Cmd+2`: ETFs/Instruments.
- `Ctrl/Cmd+3`: Fund Detail.
- `Ctrl/Cmd+4`: Jobs.
- `Ctrl/Cmd+5`: Alerts.
- `Ctrl/Cmd+6`: Documents.
- `Ctrl/Cmd+I`: toggle inspector.
- `Ctrl/Cmd+B`: toggle left navigation.

## Table And Inspector Model

- Prefer `egui_extras::TableBuilder` for scan/sort/select data. Use `egui::Grid` for compact key/value facts, settings forms, metadata, source/provenance summaries, and inspector facts.
- Grid cells should reserve enough key/value width, truncate compact values only when needed, and expose full values through tooltips or copy actions. Shared helpers live under `src/ui/`.
- Main pages use flexible available-width/available-height sizing where practical. Side detail panels yield width to central tables on smaller windows, and wide screens keep table plus inspector/detail panes visible.
- Portfolio, ETFs, Holdings, Dividends, Documents, Jobs, Alerts, and chart data tables keep explicit selected/sort/filter state where relevant.
- Most operational tables support click-to-sort headers with `↑`/`↓` markers and predictable text, numeric, or date-like ordering.
- Portfolio, ETFs, Documents, Jobs, Holdings, Alerts, Dividends, and chart rows expose right-click/context-menu actions where they are useful.
- Portfolio, Holdings, Documents, Jobs, and Alerts have compact case-insensitive filters local to each page.
- Double-clicking portfolio/fund/holding source rows opens through the navigation stack where applicable; double-clicking a document row opens an in-app Document Viewer.
- The Document Viewer shows mock metadata, source/status, a stable mock URI, content-hash/change metadata, extracted fields, change summary, and a placeholder preview for future PDF rendering.
- The context strip exposes Back, Forward, Home, and compact breadcrumbs such as `Main Portfolio > VUSA`.
- `AnalysisSubject` is the lightweight subject model for things that can be opened, inspected, held, plotted, compared, or drilled into. It currently covers workspace portfolios, funds, fund listings, holdings, cash, and synthetic models without erasing their domain differences.
- The Hierarchy page renders an investable tree with workspace portfolios, mock sub-portfolios, ETF listings, and look-through holdings.
- The right inspector is resizable and context-sensitive: it shows selected instrument metadata and page-specific selected row details for positions, charts, distributions, holdings, documents, jobs, and alerts.
- Portfolio and instrument inspectors expose quick actions such as Open, Plot Price, Plot Value, Plot NAV vs Price, Plot Distributions, and Explain Value.
- Manual override status is visible in Portfolio cells (`MANUAL`) and dependent values (`DERIVED`/`EST`); Analytics shows a compact override list with row-level clear actions.
- Alert read/dismiss controls remain local mock UI state.
- Important row values support context-menu copy actions. Portfolio, ETF/Fund, Document, Jobs, and Chart flows use `COPIED: ...` feedback when data is copied to the clipboard.
- Clickable rows and editable cells use cursor affordances where they clarify behavior; editable portfolio cells expose edit/override tooltips.

## Charts And Plot Requests

- Plotting is a first-class workflow: table actions, Compare, and commands create a `PlotRequest`, then the Charts page renders the active request.
- `src/timeseries.rs` defines mock `TimeSeries`, `TimeSeriesPoint`, and `TimeSeriesKind` data. Dates remain strings for now.
- Mock time-series data includes ETF prices, VUSA NAV, VUSA distributions, portfolio value, and projected income.
- The Charts page uses `egui_plot` for utilitarian line plots and keeps source/status labels plus a sortable data table visible.
- Charts expands into available central-panel width/height, keeps controls wrapped compactly, uses the plot as the main flexible region, and avoids squeezing the plot with metadata when the window is narrow.
- Charts has a compact subject picker, series preset picker, source selector/fallback indicator, range selector (`1M`, `3M`, `6M`, `1Y`, `All`), recent plot history, overlay picker, clear-overlay action, source/status metadata, and a combined series table.
- `compare VUSA ISF` opens Compare. `plot VUSA vs ISF` opens Charts with a comparison overlay. The Compare page also has `Plot Comparison`, which navigates to Charts with both series.
- `spread VUSA JEPG`, `VUSA - JEPG`, and `plot spread VUSA JEPG` model 1-to-1 left-minus-right relationships. Spreads are currently mock/derived UI state, not real analytics.
- Fund Detail uses the same time-series model for inline Price/NAV charts and chart-data tables.
- Curves uses validated `YYYY-MM-DD` date text input. The current generated `egui_extras` docs for this dependency set do not expose `DatePickerButton`, so a native date picker is deferred until the dependency provides one or a lightweight date widget is introduced.

## Settings And View State

- Theme and density changes apply immediately to the egui context and are persisted with existing shell preferences.
- Application zoom applies through the egui context, is clamped to a workstation-friendly range, is available from the View menu, command box, Settings, and keyboard shortcuts, and is persisted with shell preferences.
- API-like text fields and refresh/base-currency edits are pending until Apply; Revert restores active settings. Enter applies pending field edits when focused.
- Settings and UI-state JSON writes are debounced so typing or panel resizing does not write every frame. App save/exit still forces a final write.
- Settings/About expose storage root, version folder, config/settings/UI-state/cache/data/export/log paths, schema version, cache status, and migration status. Path actions copy the path; destructive storage reset/clear actions are not implemented without confirmation.
- Default source policy is mock/local state with options such as Canonical, Issuer preferred, Market data preferred, Manual preferred, and specific-source persistence support.
- `src/ui_state.rs` contains a lightweight future `WorkspaceView`/`AppModel` sketch so current global settings remain separable from future per-view state such as page, navigation, selection, active plot, and table namespace.
- The UI distinguishes active subject from selected subject. Active subject drives page-level actions such as `plot active`; selected row/cell/subject drives `copy selected`, `plot selected`, and row-specific context actions.

## Status And Source Tags

- Status/source tags remain compact and visible in tables, context, inspector, Settings, and the `legend` command.
- Common tags include `FRESH`, `STALE`, `PENDING`, `FAILED`, `MOCK`, `SEED`, `EST`, `MANUAL`, `CONFLICT`, `AMBIG`, `MISSING`, `QUEUED`, `RUNNING`, `DONE`, and `SRC: ...`.
- Source selection is explicit where mock data has more than one source. If a requested source is unavailable, the UI falls back to canonical/default source and shows the fallback status instead of hiding provenance.
- Mock source availability is subject- and data-kind aware for price, NAV, holdings, distributions, facts, documents, FX, and derived values. Normal fallback is not treated as an error; missing source availability is the warning case.
- Analytics includes a compact Diagnostics section for fresh/stale/missing/suspicious rows, manual overrides, estimated/derived values, failed jobs, ambiguous instruments, mock/seed rows, and source conflicts.

## Workstation UI Philosophy

The GUI should feel like a compact personal financial analysis terminal: dense, source-aware, keyboard-friendly, table-first, flexible under resizing, and built for investigation. Menu and command actions may be mock/no-op while the backend is unstable, but the app should always make data mode, status, freshness, and source/provenance visible.

Top-row layout is intentionally sparse: navigation and command/search live in the command row; active/selected context lives in the context strip and inspector; operational status belongs in the status bar. Shell sizing uses `src/ui/metrics.rs` for common spacing, row heights, panel widths, and breakpoints rather than scattering new magic numbers.

## Architecture

- `src/app.rs`: `eframe::App` shell, menu/command/status bars, navigation, page routing, and explicit page state.
- `src/app_info.rs`: app name, package version, alpha/mock status, and native title helper.
- `src/app_model.rs`: central `DashboardSnapshot`, `LoadState`, refresh status, selected fund/listing context, investable tree, and mock time-series data.
- `src/domain.rs`: GUI/domain-facing data structures, `AnalysisSubject`, investable hierarchy nodes, dependency/value trace models, and future PnL/projection data shapes.
- `src/navigation.rs`: drilldown stack, Back/Forward/Home behavior, and breadcrumb entries.
- `src/charts.rs`: plot request and chart panel state models.
- `src/compute/diagnostics.rs`: data-quality aggregation for the Analytics diagnostics panel.
- `src/timeseries.rs`: time-series domain model and lookup helpers.
- `src/api/`: `DataProvider` boundary plus placeholder API config/provider types and request/response skeletons for future non-blocking loading.
- `src/command.rs`: testable command matching, command outcomes, and session command history.
- `src/debounce.rs`: lightweight debounced value helper for search and settings persistence.
- `src/filter.rs`: shared case-insensitive filter matching helpers.
- `src/mock_data.rs`: static mock data and mock instrument resolver.
- `src/pages/`: immediate-mode page rendering only.
- `src/source.rs`: source-selection, source-policy, and fallback-resolution helpers.
- `src/storage/`: app data path resolution, versioned storage layout, JSON manifest/settings/UI state, cache policy scaffolding, and migration planning.
- `src/ui/`: small UI helpers for key/value grids, validated date input, and layout metrics.
- `src/compute/`: non-UI compute stubs for portfolio totals, exposure aggregation, NAV, regressions, curves, and diffs.
- `src/format.rs`: formatting helpers shared by pages and tests.
- `src/ui_state.rs`: explicit layout/panel visibility state and future single-view/tab-state sketch.

## Mock-Only Areas

- No HTTP calls are made.
- Refresh reloads local mock data, updates the mock last-refresh timestamp, and reports `CMD: refreshed mock data`.
- Portfolio hierarchy and chart series remain local/mock data. They are shaped for future provider hydration but do not call a backend.
- Add Instrument uses a mock resolver for resolved, ambiguous, not-found, and pending-backfill cases.
- Job `Run now` and menu-triggered job actions only record local mock UI feedback.
- Analytics, Curves, Compare, Spreads, and Changes use deterministic mock calculations or placeholders.
- Menu actions for imports, exports, data refreshes, explanations, and job triggers update mock status text only.
- Auth settings are placeholders and do not store real secrets.

## GUI Data Contract / Future API Expectations

Pages receive data from `DashboardSnapshot` and do not construct mock data directly. The `DataProvider` trait defines the current read/resolve surface:

- workspaces
- funds and listings
- portfolio summary and positions
- prices and other time series
- NAV time series
- distributions
- holdings and exposure
- documents
- scheduled jobs and job runs
- alerts
- FX rates, eventually
- manual overrides, eventually
- instrument resolution

The future REST client should implement `DataProvider` or a similar boundary, then hydrate `DashboardSnapshot` off the UI thread.

`DataRequest` and `DataResponse` outline the future worker boundary for loading dashboards, refreshing all data, resolving instruments, running jobs, and loading fund detail. Real network/database work should happen outside the egui render loop and flow back into app state through that boundary.

The current data-flow rule is:

```text
raw provider data + local overrides -> effective data -> compute module -> derived/explainable result -> UI view
```

Manual overrides are replayed after mock refresh and before portfolio hierarchy or analytics views consume positions.

Backend/API work should preserve these GUI-side concepts:

- Fund identity and listing identity are distinct; ticker is not identity.
- One fund may have many listings with different tickers, currencies, exchanges, FIGIs, and SEDOLs.
- A portfolio may contain fund listings now and may later contain funds, cash, synthetic models, or other portfolios.
- Time series should carry subject, kind, unit, source, status, and point-level source/status.
- Displayed values may be raw, manual, derived, or estimated.
- Local overrides are currently GUI-only; future sync must not assume every displayed value is backend-owned.
- Freshness fields and last-refreshed timestamps must survive provider hydration.
- Source/provenance tags such as `SRC: seed`, `SRC: mock`, `SRC: issuer`, `SRC: stooq`, `SRC: manual`, and `SRC: derived` are part of the workstation contract, not decorative text.

## Compute / Analytics Direction

`src/compute/` is the home for non-UI calculations. It currently contains lightweight mock/simple logic for portfolio totals, nested investable/effective values, dependency traces, exposure aggregation, NAV, regressions, curves, and diffs. Future pricing, re-pricing, NAV, curve, regression, PnL explain, projection/what-if, and 1-to-1 spread engines should expand there or behind similarly isolated modules, not inside egui page rendering.
