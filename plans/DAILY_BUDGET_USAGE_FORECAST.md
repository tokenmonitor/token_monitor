# Daily Budget: Usage and Forecast views

Status: design agreed with Austin on 2026-12-17, not started. Needs agreement from Angel (@gubatron) before code, because it replaces the "Last 7 days / Full week" switch from 1.16.1 and 1.16.4. Applies to the shared UI in `common/`, so macOS, Windows and Linux change together.

## Goals

- Every provider's Daily Budget chart starts on the first day of that provider's subscription window, has exactly seven bars, and spaces them the same way.
- One toggle, **Usage | Forecast**, replaces **Last 7 days | Full week**.
- Gemini gets Daily Budget charts like every other provider.

## Decisions

### Views

- **D1** The Daily Budget card header has a two-button toggle named **Usage** and **Forecast**. Usage is the default. The choice is shared by every provider panel.
- **D2** **Usage** shows what was used. Past days and today draw their usage against the daily allowance, as in 1.16.0. Days still to come draw as empty grey bars labelled 0%.
- **D3** **Forecast** uses **pour-over, last day first, red and yellow**:
  - Usage beyond the allowance earned so far (pool used minus daily share times days elapsed) spills into the days still to come.
  - It fills the last day of the window first and works backwards, so the days nearest to today stay free longest.
  - The back of every bar stays grey. The part of a day already used up is filled yellow when the day is partly used and red when nothing is left. Fully free days have no fill.
  - Fills use the budget colours at 27% strength, with a rounded top like the other bars.
  - The label under each day ahead is what is still free that day: green when the full allowance is free, yellow when partly used, red when none is left.
  - When the provider is under pace, nothing spills and every day ahead shows its full daily share in green.
- **D4** Earlier windows are always shown as Usage. The Forecast button is disabled while paging back.

### Layout

- **D5** The first bar is the first day of the provider's subscription window, in both views. Every page has seven bars. The previous and next buttons page one window at a time.
- **D6** The spacing between bars is the same on every provider panel.
- **D7** This applies to Grok, Grokbot, Cursor, Claude and Gemini. Grok no longer builds its own week from a separate source that can give eight bars on the reset morning.

### Gemini

- **D8** Gemini gets a Daily Budget card for **each quota group that has a weekly window**. The 5-hour window gets no chart, as on Claude and ChatGPT.
- **D9** **Each pool is followed by its own chart.** The order is pool card, chart, next pool card, next chart. It is not all pools first and then all charts. The group name appears under the "Daily Budget" title only when the account has more than one group.
- **D10** Each group's chart starts on its own weekly window start, so two groups can start on different days.
- **D11** Gemini keeps a small daily history per group, because the Antigravity CLI (`agy usage --json`) only reports what is left now.
  - It cannot be backfilled. Charts fill in from the day the update is installed, and the previous button stays disabled until there is earlier history.
  - An unused window has no fixed reset time (it moves on every check). Until a group is used, its chart shows seven empty bars starting today with "No usage yet", and the first bar becomes the first day of use.

## Open

- **O1** Cursor and OpenCode are monthly plans. Proposal: seven-day pages counted from the billing date (days 1 to 7, 8 to 14, and so on) instead of Monday to Sunday weeks. Not yet agreed.
- **O2** Whether the Usage / Forecast choice is saved in settings or resets to Usage on restart. Proposal: in memory only.
- **O3** Agreement from Angel to retire the rolling "Last 7 days" view. The rolling data stays for MCP and history.

## Review material

Interactive wireframes built from Austin's own usage data (not committed): the Claude and Grokbot panels, and the Gemini panel with the single-group, used and two-group states.
