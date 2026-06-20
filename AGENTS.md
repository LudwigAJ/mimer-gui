# Agent Notes

This is a Rust `egui`/`eframe` GUI project. Keep the interface dense, practical, and workstation-like.

## Working Rules

- Search local egui examples/docs before using unfamiliar egui APIs:
  - `references/egui/examples`
  - `target/doc`
- Keep rendering immediate-mode. Do not store widget objects as state.
- Keep UI state explicit in structs such as `MimerApp`, page state structs, and `DashboardSnapshot`.
- Keep financial/domain logic out of page rendering. Put reusable calculations under `src/compute/`.
- Keep API/client-facing structs and the data boundary separate from pages.
- Use `AnalysisSubject`/investable-style abstractions for open, plot, compare, and drilldown workflows, but do not make every domain object literally the same type too early.
- Do not use modals for primary drilldown navigation. Use the navigation stack, Back/Forward/Home, and breadcrumbs for deep inspection.
- Keep chart data, time-series lookup, and `PlotRequest` construction separate from chart rendering.
- Use `AnalysisSubject`, `PlotRequest`, and `NavigationStack` for open, plot, compare, and drilldown workflows rather than ad hoc page jumps.
- Keep plot history, selected chart subject, overlays, and chart options in explicit state; do not store egui widgets.
- Keep analytical engines in `src/compute/`; future PnL explain and projection modules should consume effective data, not raw UI table values.
- Do not block the UI thread with network, database, or expensive compute work.
- Keep UI responsive; do not block the egui render loop.
- Keep API loading behind `DataProvider` or request/response worker boundaries.
- Future backend hydration should update `DashboardSnapshot` through app state, not page modules.
- Do not add backend code in GUI polish tasks.
- Do not connect directly to Postgres from the GUI.
- Do not add auth, WebSockets, or async runtimes unless the task explicitly requires it.
- Prefer `egui_extras::TableBuilder` for dense tables when available.
- Avoid glossy SaaS styling, animation, gradients, decorative cards, and large padding.
- Preserve the workstation shell: menu bar, command/search, context strip, module rail, main work area, optional inspector, and status bar.
- Keep status/source/provenance visible for financial data. Prefer compact tags such as `FRESH`, `STALE`, `MOCK`, `SEED`, `SRC: issuer`, and `SRC: mock`.
- Command/search should remain useful for power users; extend it with simple mock commands before adding heavyweight UI.
- Keep command parsing and command history testable outside egui rendering.
- Keep table filters simple and page-local unless a reusable abstraction emerges naturally.
- Preserve local manual overrides through refresh; replay overrides into effective data before hierarchy, chart, or analytics views consume positions.
- Keep manual overrides local unless explicitly asked otherwise.
- Future services/API work must preserve source/status/provenance and freshness fields.
- Backend work must preserve the fund/listing distinction; ticker is not identity.
- Time series provided by services should include subject, kind, unit, source, status, and point-level provenance.

## Verification

Run these before handing off changes:

```bash
cargo fmt
cargo check
cargo clippy
cargo test
```

Fix compiler errors and reasonable clippy warnings. If a check cannot be run, state why.

## Current Boundary

Mock data is provided by `MockDataProvider`. Future API integration should plug in behind `DataProvider` and hydrate `DashboardSnapshot`; page modules should remain mostly unaware of HTTP endpoints.
