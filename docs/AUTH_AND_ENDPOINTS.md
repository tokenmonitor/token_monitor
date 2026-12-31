# Auth and endpoints

TokenMon reads usage from eight providers. None of them publishes a stable consumer API for the numbers the app shows, so six of them use the same authenticated surfaces their own web dashboards use, with defensive decoding. OpenRouter uses its documented REST API with an API key. Gemini makes no network request of its own: it runs the Antigravity CLI.

| Provider | Credential | Sent as | Endpoints |
|----------|------------|---------|-----------|
| Grok (SuperGrok) | grok.com session cookies | `Cookie` | `grok.com` gRPC-web billing |
| Grokbot | Cursor session cookie (shared with Cursor) | `Cookie`; the breakdown sends the cookie's JWT as `Authorization: Bearer` | `cursor.com/api/dashboard/get-sand-usage-status`, `api2.cursor.sh/aiserver.v1.DashboardService/GetGrokBotUsageBreakdown` |
| Cursor | Cursor session cookie | `Cookie` | `cursor.com/api/usage-summary`, `/api/auth/me`, `/api/dashboard/get-filtered-usage-events` |
| OpenCode | OpenCode console cookies | `Cookie` + `x-org-id` | `opencode.ai/console/...`; plus the local `opencode.db` |
| Claude | claude.ai session cookies | `Cookie` | `claude.ai/api/organizations/{org}/usage` |
| ChatGPT | chatgpt.com session cookie, exchanged for an access token | `Cookie`, then `Authorization: Bearer` | `chatgpt.com/api/auth/session`, `/backend-api/wham/usage` |
| OpenRouter | API key (`sk-or-…`) | `Authorization: Bearer` | `openrouter.ai/api/v1/key`, `/credits`, `/activity` |
| Gemini | None of its own: the Antigravity CLI (`agy`) holds the Google login | n/a | runs `agy usage --json` locally |

## Shared mechanics

### Sign-in and cookie capture

Every cookie-based provider signs in inside an embedded `WKWebView` (`ProviderSignInSheet` / `SignInBrowserView`). Each provider's session (`ProviderAuthSession` subclass) owns its own `WKWebsiteDataStore.nonPersistent()`, so a sign-in page only ever sees that provider's cookies and nothing is written to the default WebKit store.

When the flow returns to the provider's own page, `WebKitCookieCapture` reads that isolated store and keeps only cookies whose domain matches the provider's hosts (`Domain.matches`: exact host or a dot-suffix, never a substring). It then narrows them to the provider's **essential cookie allowlist**, and capture succeeds only once the preferred session cookie is among them. A stored header is narrowed again on every read (`ProviderAuthSession.pruneCookieHeader`), so requests carry only allowlisted cookies.

| Provider | Hosts the session belongs to | Essential cookies |
|----------|------------------------------|-------------------|
| Grok | `grok.com`, `x.ai` | `sso`, `sso-rw` |
| Cursor (and Grokbot) | `cursor.com`, `cursor.sh`, `authenticator.cursor.sh` | `WorkosCursorSessionToken` |
| OpenCode | `opencode.ai`, `auth.opencode.ai` | `auth`, `provider`, `__Host-console_session` |
| Claude | `claude.ai`, `www.claude.ai`, `api.claude.ai` | `sessionKey`, `lastActiveOrg` |
| ChatGPT | `chatgpt.com`, `www.chatgpt.com`, `auth.openai.com`, `api.openai.com` | the `__Secure-next-auth.session-token` family (including chunks `.0`, `.1`, …) |

Hosts that only take part in sign-in, such as `accounts.spacexsi.com` / `x.com` for Grok or GitHub / Google for Cursor and OpenCode, are allowed to load in the sign-in view but their cookies are never captured. Any other page is refused, and the window names the refused host.

Grok and Cursor share one xAI account page, so both windows allow the same hosts (`XAI_SIGN_IN_HOSTS` in `tokenmon-core`): `accounts.x.ai` and `accounts.spacexsi.com` serve the page, `auth.x.ai`, `auth.spacexsi.com`, `auth.grok.com`, `auth.cursor.com`, `auth.grokusercontent.com` and `auth.grokipedia.com` set its cookies, and Google, Apple, GitHub and X are its sign-in buttons. xAI publishes [the domains its sign-in needs](https://grok.com/help/troubleshooting/sign-in-domains); of `grokusercontent.com`, which serves user-generated content, only the `auth.` host is allowed. An email shown for the account comes from the provider's API or a plausible email-shaped cookie value; nothing else is inferred.

ChatGPT's session cookie rolls: `/api/auth/session` returns a renewed `Set-Cookie`, which `applyRefreshedCookies` folds back into the stored header (only for essential cookies; a renewed chunk replaces the whole chunk family).

### Requests

Provider requests go through the shared HTTP client in `common/` (`tokenmon-core`): an ephemeral session with no cookie jar (`httpCookieStorage = nil`, `httpShouldSetCookies = false`) and no URL cache. The stored credential is sent in an explicit `Cookie` or `Authorization` header, a provider's `Set-Cookie` never lands in a shared jar, and authenticated JSON is never written to disk. Requests carry `Accept: application/json` and `User-Agent: TokenMon/<version>`, plus the `Referer` / `Origin` the provider's own page would send.

At launch `LegacyCacheCleanup` clears `URLCache.shared` and `HTTPCookieStorage.shared` and deletes, once each, the files `URLSession.shared` can leave for provider requests: responses in `~/Library/Caches/com.modelmonitor.app/Cache.db` and `fsCachedData/`, and cookies in the shared jar `com.modelmonitor.app.binarycookies` (under `~/Library/HTTPStorages/` or `~/Library/Cookies/`). The update check uses `URLSession.shared`, so `Cache.db` can hold the public GitHub release feed.

Response mapping (`AuthenticatedRequest.responseError`, `ProviderHTTP`):

| Response | Result |
|----------|--------|
| Bot-protection challenge: any status with a `cf-mitigated` header, or a 403 with an HTML body | Transient error ("blocked by a bot-protection check… Retrying."); never counts against the session |
| 401 / 403 | `.unauthorized` (Grokbot: a non-challenge 403 means the account has no Bot access, a transient error) |
| Other non-2xx | `.badResponse("HTTP <status>")`; the body is never shown, and is logged only privately |
| Transport failure | `.network` |

Some providers signal an expired session without a 401: Grokbot and OpenCode are redirected to a login page (followed by `URLSession`, so the client checks the final URL or the non-JSON body), and some payloads carry `error: not_authenticated`. Each client maps these to `.unauthorized` too.

### Session invalidation: three strikes

A single rejection can be a token-exchange hiccup or an edge challenge, and invalidating deletes the stored credential, so it takes **three consecutive** `.unauthorized` / `.notSignedIn` results on the live session (`ProviderAuthSession.authFailureThreshold = 3`) before a session is invalidated. Any successful request resets the count (`recordAuthSuccess`). The rule applies to every provider, including OpenRouter's API key and Grokbot (which counts against the shared Cursor session).

On the third strike `markSessionInvalid` clears the stored credential and the provider's browser cookies so "Sign in again" cannot recapture the same expired session. Usage history is kept, and the account identity survives so a re-login to the same account continues it. An explicit **Sign Out** clears the credential and fires `signedOut`, which drops the displayed snapshot; stored history and the account identity are kept. `accountReset` fires only when a different account signs in, and drops the previous account's stored history.

Every poll captures the session's `sessionGeneration` before its request and checks it afterwards (`isCurrent(_:)`), so a response that arrives after a sign-out or account switch is discarded and cannot count as a strike against the new session.

### Credential storage

Secrets live in the login Keychain and are never stored unencrypted; identifiers that cannot authenticate stay in files.

- **Keychain** (`KeychainVault`, viewed per provider through `KeychainCredentialStore`): one generic-password item, service `com.modelmonitor.app.credentials`, account `vault`, holding a JSON object keyed by `<prefix><key>` (for example `chatgpt_auth_session`, `openrouter_auth_key`); accessible after first unlock, this device only, never synced. Secrets are each cookie provider's `session` header and OpenRouter's `key`. A single item means a new build triggers one access prompt, not one per provider. The vault is read once and cached, so polling does not touch the Keychain every tick. If the user refuses the read, every secret reads as missing and the vault is never written for the rest of the process. Secrets stored as separate per-account items under the same service are copied into the vault the first time their account is read; the separate item is deleted when the Keychain allows it, and each account is checked only once.
- **Files** (`~/Library/Application Support/TokenMon/`, folder `0700`, files `0600`): the account email and identity, and OpenCode's workspace id, as `<prefix><key>.dat`.
- **No file fallback** (`SecretRoutingCredentialStore`): a secret goes to the Keychain or nowhere. When the Keychain write fails or does not read back intact, the save throws `CredentialStoreError.secureStoreRefused`; the sign-in fails with "Couldn't save your sign-in securely. TokenMon never stores credentials unencrypted. Check your login Keychain, then try again." and the user stays signed out.
- **Migration** (`SecretRoutingCredentialStore`, at launch): a secret an older build left in a `.dat` file is copied into the Keychain, read back to verify it, and the file is deleted. If the Keychain refuses it, the plaintext file is deleted anyway and the secret is removed from the vault, so that provider needs a new sign-in. Secret values are never logged.

Release builds are ad-hoc signed, so macOS ties Keychain access to the exact binary. After each update macOS asks once whether the new build may read the TokenMon item; choosing **Always Allow** stops the prompt until the next update.

The XCTest host uses `InMemoryCredentialStore` and never reads, migrates, or writes real credentials.

## Grok (SuperGrok weekly pool)

Sign-in starts at `https://grok.com/sign-in?return_to=/?_s=usage`, which redirects to the xAI account page; capture runs once the flow returns to `grok.com`.

On The X Subscription the weekly pool is read through the Cursor session. Each product's share still comes from `grok.com`, so the Grok tabs ask for that sign-in while it is missing.

| Method | URL | Notes |
|--------|-----|-------|
| POST | `https://grok.com/grok_api_v2.GrokBuildBilling/GetGrokCreditsConfig` | gRPC-web+proto, empty frame body. Used %, period start, reset, product mix |
| POST | `https://grok.com/prod_mc_billing.ConsumerUiSvc/GetRemainingResets` | Same request shape. Saved reset coupons; requested after a successful billing call, at most every 30 minutes |

A 401/403 from the billing endpoint is `.unauthorized`. A gRPC status in the HTTP headers (trailers-only reply) or in the trailer frame is checked before parsing.

### gRPC-web request shape

```
POST /grok_api_v2.GrokBuildBilling/GetGrokCreditsConfig
Content-Type: application/grpc-web+proto
x-grpc-web: 1
x-user-agent: connect-es/2.1.1
Origin: https://grok.com
Referer: https://grok.com/?_s=usage
Cookie: sso=…; sso-rw=…

Body: 00 00 00 00 00   # empty gRPC-web data frame
```

Observed CreditsConfig paths: `[1,1]` used%, `[1,4]` period start, `[1,5]` reset, `[1,7]` product sub-messages (enum field 1 + percent field 2).

Product mix must be paired **inside each field-7 sub-message**. Flat-zipping all enums with all percents misassigns usage when a product (e.g. Voice at 0%) omits its percent field — later slices shift onto the earlier enum.

Product-type enums (field 1 inside each field-7 message):

| Enum | Product | Evidence |
|-----:|---------|----------|
| 1 | API | Inferred (sequential; not in 2026-07-28 capture) |
| 2 | Grok Build | Live 2026-07-28 (30%) |
| 3 | Other | Live 2026-07-28 (1%) |
| 4 | Chat | Live 2026-07-28 (21%) |
| 5 | Imagine | Live 2026-07-28 (12%) |
| 6 | Voice | Inferred (sequential; 0% omitted from capture) |

### Daily use

The billing API returns no per-day series:

| Endpoint | Result |
|----------|--------|
| `GetGrokCreditsConfig` | Cumulative weekly `%` + product mix + period start/end only |
| `GetGrokUsageInfo` / `GetGrokBuildBillingHistory` | HTTP 200, **empty body** (even with period params) |
| `GetUsage` / `GetDailyUsage` | Empty or 404 |

The daily chart is therefore built from local samples (`GrokDailyUsageBuilder`):

1. It shows the **billing-period** week: seven days starting at the previous reset's calendar day (for example Thu→Wed). On the reset day itself, before the reset instant, the running period still owns today, so the reset day appears as an eighth bar, and the chart's seven-bar page ends on it.
2. Bars are deltas between successive local end-of-day samples in the same billing period. They stay empty until two same-period sample days exist.
3. A period rollover advances the whole window; two periods never share a bar.
4. Past weeks (chevron left) anchor to that week's own reset from local samples, so last week's bars remain after the weekly reset.

When the billing payload carries no product breakdown, the UI synthesizes a single **Other** segment so the segmented bar still renders.

### Saved resets

`GetRemainingResets` returns one field-10 message per unused coupon: token id (field 10), granted-at Timestamp (field 20), expires-at Timestamp (field 30, seconds in its field 1). Only the expiry is read; the token id is never decoded. Coupons that have not expired are counted. The call is best-effort: any error (including a Cloudflare challenge or 401) keeps the last count, shows nothing, and never counts toward the session's strikes. An empty reply means no coupons.

## Grokbot (Grok Bot)

Grok Bot is an xAI product but a **Cursor-backed** one: the desktop app bundle is `com.anysphere.sand`, its onboarding lives at `cursor.com/bot/onboarding`, and it talks to `api2.cursor.sh` / `api3.cursor.sh`. "Sand" is the name the wire protocol uses. TokenMon reuses `CursorAuthSession` (the `WorkosCursorSessionToken` cookie) rather than owning a second store, and Grokbot rejections count toward the Cursor session's three strikes.

| Method | URL | Notes |
|--------|-----|-------|
| POST | `https://cursor.com/api/dashboard/get-sand-usage-status` | Body `{}`, `Referer: https://cursor.com/bot`, `Origin: https://cursor.com`; REST wrapper over `aiserver.v1.GetSandUsageStatusResponse` |

Response fields consumed (protobuf-es emits camelCase over JSON; the parser also
accepts the proto names):

| Field | Use |
|-------|-----|
| `usage_percent` | Weekly used % |
| `next_reset_timestamp_utc` | Reset instant — the anchor for every window |
| `current_period_start` | Period start; with the reset it yields the real period length |
| `included_limit_zero`, `has_non_zero_included_limit` | Whether the plan includes an allowance at all |
| `included_usage_super_grok_plan`, `grok_plan_label` | Which subscription funds the allowance |

### Usage breakdown

| Method | URL | Notes |
|--------|-----|-------|
| POST | `https://api2.cursor.sh/aiserver.v1.DashboardService/GetGrokBotUsageBreakdown` | Connect RPC, body `{}`, `Connect-Protocol-Version: 1`, `Authorization: Bearer <JWT>` |

The dashboard's REST wrapper does not expose this method, so it is called on the
RPC host, which takes a bearer token instead of the cookie. The token is the JWT
inside the stored `WorkosCursorSessionToken` (value `<user id>::<JWT>`,
percent-encoded); nothing new is stored.

The response's `breakdown` oneof holds one unit: `weeklyLimitPpm` (parts per
million of the weekly allowance), `billingCyclePpm` (of the billing cycle's), or
`billedCents` (on-demand accounts). Each holds `periodStartMs` / `periodEndMs` and
`bySource` rows `{dayMs, source, ppm | cents}`, one per UTC day and source, where
`source` is `GROK_BOT_USAGE_SOURCE_{USER, AUTOMATION, AGENT, GROUP, OTHER}`
(shown as You, Routines, Bot to Bot, Group chats, Other, the Grok Bot app's
labels). `byBot` rows split the same usage by bot id; bot names are not included
and are not used.

The breakdown is fetched only after a successful usage-status call, and only adds
detail: a failure keeps the last breakdown, shows no error, and does not count
toward the Cursor session's strikes.

**One endpoint covers both purchase channels.** Grokbot is sold through Cursor
*and* through SuperGrok; when a SuperGrok plan pays for it, the plan fields are
populated and the rest of the payload is identical.

**Signed-out behaviour:** an expired session returns `307` to
`api.workos.com/user_management/authorize`. `URLSession` follows it and lands on
an HTML page, so the client treats any non-JSON body as `unauthorized` rather
than a decode failure.

**Usage window:** `next_reset_timestamp_utc` is the only anchor. When it is
absent the snapshot carries `resetsAt == nil` and the panel withholds both the
weekly caption and the Daily Budget bars.

**Early resets:** the provider may reset everyone mid-cycle. It shows up as
`current_period_start` jumping forward to a date before the previous
`next_reset_timestamp_utc`, together with a used-% drop of at least
`Percent.resetDropFloor`. Detection uses only those two fields; see `QuotaWindowTransition` and the data-flow notes in
the provider crates under `common/crates/`. A payload whose reset instant stays put while the period
start moves still anchors the bars to the new start, over 7 bars.

## Cursor

Sign-in starts at `https://cursor.com/dashboard/usage` (WorkOS, with GitHub / Google as identity hosts).

| Method | URL | Notes |
|--------|-----|-------|
| GET | `https://cursor.com/api/usage-summary` | Plan pools (Total, Auto, API), on-demand spend, billing cycle start and end |
| GET | `https://cursor.com/api/auth/me` | Account email; best-effort |
| POST | `https://cursor.com/api/dashboard/get-filtered-usage-events` | JSON `{startDate, endDate, page, pageSize}` (epoch ms as strings), `Origin: https://cursor.com`. Paged once per billing-cycle window and cached between polls; feeds the hourly and daily breakdowns |

The billing cycle comes from the usage summary; when only one bound is known, `DailyBudget.subscriptionMonth` infers the other by one calendar month, anchored to the known day.

## OpenCode

OpenCode has two sources.

**Console (official Go usage).** Sign-in starts at `https://opencode.ai/console/login`. The `wrk_…` workspace id in the post-sign-in URL is stored (file, not Keychain) and preferred.

| Method | URL | Notes |
|--------|-----|-------|
| GET | `https://opencode.ai/console/api/go/status` | Header `x-org-id: wrk_…`. `access.meters.{fiveHour,week,month}` with `limitMicroCents` / `usedMicroCents` and resets |
| GET | `https://opencode.ai/console/api/orgs` | Workspaces on the account; searched in turn for the one that holds a Go seat |
| GET | `https://opencode.ai/console/auth/session` | Account email; best-effort |

An expired console session redirects to `/console/login` (or `/auth/authorize`, `/auth/login`) instead of returning 401; the client checks the final URL and maps it to `.unauthorized`. A 403 on an org-scoped request means that workspace was refused, so the client tries the next workspace instead of counting a strike. When the console session expires the panel keeps showing the local estimate.

**Local database.** TokenMon reads `~/.local/share/opencode/opencode.db` (the real home directory, resolved with `getpwuid_r`) **read-only** with SQLite, to estimate model costs and hourly / daily activity. The file never leaves the Mac, and the database is re-read only when it changes.

## Claude

Sign-in starts at `https://claude.ai/new`.

| Method | URL | Notes |
|--------|-----|-------|
| GET | `https://claude.ai/api/organizations/{org}/usage?cedar_ember=1` | `{org}` is the `lastActiveOrg` cookie value; `Referer: https://claude.ai/`. Five-hour and weekly pools (`five_hour`, `seven_day`, or the `limits` list) with `utilization` and `resets_at`, plus saved resets in `cedar_ember` |

`cedar_ember` holds the "Reset for free" grants from Claude Settings → Usage: `{"eligible": true, "grants": [{"resets_left", "resets_total", "paused", "starts_at", "ends_at", …}]}`. A grant counts while it is not paused, has started and has not expired; `resets_left` of each such grant is summed, and the soonest `ends_at` is the next expiry. A grant with an unreadable count, pause state or bound is dropped without hiding the others. Grant ids are not read.

`lastActiveOrg` also identifies the account, so a capture for a different org fires `accountReset`.

## ChatGPT

Sign-in starts at `https://chatgpt.com/`.

| Order | Method | URL | Notes |
|------:|--------|-----|-------|
| 1 | GET | `https://chatgpt.com/api/auth/session` | Cookie only. Returns the web `accessToken` and renews the rolling session cookie |
| 2 | GET | `https://chatgpt.com/backend-api/wham/usage` | Cookie + `Authorization: Bearer <accessToken>` + `ChatGPT-Account-Id` (from the token's `https://api.openai.com/auth` claim). `rate_limit` windows, plus saved Codex resets in `rate_limit_reset_credits.available_count` |

The access token is cached in memory (`ChatGPTAccessTokenCache`) until five minutes before its JWT `exp`, and never longer than 30 minutes, so the session exchange still runs regularly and keeps the cookie fresh. A rejection clears the cached token. A sign-in page returned instead of the session JSON is reported as a bad response.

## OpenRouter

No browser sign-in: the user pastes an API key (`sk-or-v1-…`) in Settings. It is stored in the Keychain vault as `openrouter_auth_key`.

| Method | URL | Notes |
|--------|-----|-------|
| GET | `https://openrouter.ai/api/v1/key` | Key limit, usage, and reset; required |
| GET | `https://openrouter.ai/api/v1/credits` | Account credits; management keys only, so a failure degrades quietly |
| GET | `https://openrouter.ai/api/v1/activity` | Daily activity; management keys only, so a failure degrades quietly |

All three send `Authorization: Bearer <key>`. A rejected key follows the same three-strike rule.

## Gemini

TokenMon never sees a Google credential. It runs the user's installed Antigravity CLI and parses its output; the CLI talks to Google with its own login.

| Step | Command | Notes |
|------|---------|-------|
| 1 | `agy usage --json` | Quota groups (`Gemini Models`, `Claude and GPT models`), each with a `5h` and a `weekly` bucket carrying `remaining_fraction` and `reset_time`. Run with a timeout; stdout only |

`agy` is looked up on `PATH` and in the usual install folders. If it is missing, or signed out, the panel shows the setup message and a button to the Antigravity page; it is never treated as a TokenMon sign-in. A group that has not been used reports a remaining fraction of 1 and the Unix epoch as its reset time; the epoch is read as "no reset". Gemini is off until the user enables it in Settings.

## Update checks

Not a provider, but the app's only other network traffic (Settings → Check for updates; every 6 hours when automatic checks are on):

| Method | URL | Notes |
|--------|-----|-------|
| GET | `https://api.github.com/repos/<owner>/<repo>/releases/latest` | Unauthenticated |
| GET | `https://github.com/<owner>/<repo>/releases/download/…` | Release zip / pkg; redirects are allowed only to `objects.githubusercontent.com` and `release-assets.githubusercontent.com` |

See [macos/docs/NOTARIZATION.md](../macos/docs/NOTARIZATION.md) for how a download is verified before it is installed.

## Local read-only MCP server

On macOS, Windows and Linux, open **Settings → Data → MCP**. The listener is off by default. Enabling it generates a random bearer in the app's secure vault. The settings file contains only the switch and port. The default Streamable HTTP endpoint is `http://127.0.0.1:47291/mcp`. Change the TCP port with **Save**. **Refresh** checks the listener. Use the eye button to reveal the bearer, **Copy** to copy it, or **Replace API Key…** to revoke it and issue a new one.

Keep the bearer out of shell history, source control, screenshots and chat. Give it only to a trusted local client using its secret store. For Codex, inject `TOKENMON_MCP_TOKEN` into the client process from a secret manager and use this configuration.

```toml
[mcp_servers.tokenmon]
url = "http://127.0.0.1:47291/mcp"
bearer_token_env_var = "TOKENMON_MCP_TOKEN"
```

Send JSON-RPC 2.0 using POST with `Content-Type: application/json` and `Authorization: Bearer <token>`. The server validates Host and Origin and rejects bodies larger than 64 KiB. It returns JSON and keeps no client session. Disable MCP to stop accepting connections. Replacing a key requires updating every client.

* `tools/list` advertises four read-only tools. Use `tools/call` to invoke them.
* `list_providers` reports all providers. `get_quota` adds windows. Omit `provider` for all eight or pass `claude` or `chatgpt` (Codex). Check `enabled`, `data_state`, `problem`, and `last_refreshed_at` before routing. A fresh result reflects the last successful poll. Compare timestamps against your own freshness limit.
* `window_status` distinguishes disabled, unsupported, missing, available and exhausted five-hour and weekly windows. Check individual pools for `limit_reached`, `remaining_percent` and UTC `resets_at`. Absent reset times are unknown. A stale reading cannot guarantee current capacity.
* `best_provider` ranks available pools by headroom. `get_history` accepts `provider` and 1–30 days (default 7). It uses the UTC token archive where available and otherwise falls back to local daily charts.

A client with the bearer can read usage, plan and model information even for cached history. The server exposes no provider credentials, prompts or account emails. It cannot trigger refreshes or edit settings.

## Public leaderboard

Reporting defaults to off. Settings → Data → tokenmon.xyz/leaderboard creates an Ed25519 key in the vault on first opt-in, as does **Join** on the join sheet. A backup contains `tokenmon-ed25519-v1:` followed by the 32-byte seed in hexadecimal. Keep the file secret. Anyone holding it can sign as your installation. Importing a backup does not transfer the exporting installation’s consent.

The client sends signed JSON to `https://tokenmon.xyz/api/v1/stats` with redirects disabled. The signature covers `tokenmon.xyz/v1/stats`, one NUL byte and the exact request body. The public key and signature use hexadecimal in `X-TokenMon-Key` and `X-TokenMon-Signature`. The body contains a Unix timestamp, UTC day, platform, app version and at most 64 provider/model token totals. Only the static model catalog supplies public labels. Unknowns share an `other` bucket. Cloudflare receives the network IP for rate limiting. The queue omits IP, platform and version.

The podium button beside the heart always opens the leaderboard. With sharing off, it opens the public page without an ID and sends no usage. With sharing on, it highlights your public ID and also requests today’s cumulative report at most once every five minutes. The page opens immediately, so a queued report may take a refresh to appear. This limit is independent of automatic reporting and Settings → Data → **Send now**.

Automatic reporting starts with the next full UTC day after opt-in in Settings, import or rotation. Joining from the sheet starts with the current UTC day while **Include today** is on, its default. With sharing enabled, **Send now** submits only the current UTC day’s cumulative totals. During the initial waiting period, a separate confirmation allows that one report to include usage from before opt-in. This leaves the automatic start date and interval unchanged. **Report queued** means the server accepted every batch for processing. While enabled, the app checks for changed totals every hour by default, or every 30 or 15 minutes as selected in Data. It includes today and up to 28 completed days within the consent period. Current token counts come from Claude Code, Cursor, OpenCode and OpenRouter. Restarts can resend cumulative daily counts. The server retains the maximum for each installation, day, provider and model. Totals may include overlapping sources. Public rankings show the first 16 hexadecimal digits of the public key and a seven-day total including today. Weekly reports aggregate by provider and model. Disabling submissions or rotating the key does not remove past data.

The running app listens on loopback at `127.0.0.1:47292` for `https://tokenmon.xyz`, whether or not reporting is enabled. This is separate from MCP. A `POST /join` opens the join sheet. It signs and sends nothing: the key is stored and sharing starts only when **Join** is pressed. The sheet takes an optional nickname, **Include today** and **Show my model mix** (off by default).

Nicknames are optional, public and nonunique. The join sheet and Settings → Data can publish one, and Settings can remove it. With reporting enabled, `/nickname` takes a proposal from the website. A browser may ask for permission to contact the local app. The desktop dialog shows the public ID and requested name. Declining, closing or waiting 60 seconds cancels the request.

After confirmation, TokenMon signs the exact JSON containing `changed_ms` and `nickname`, `show_mix` or both, using the separate `tokenmon.xyz/v1/profile` domain and one NUL byte. It submits directly to `https://tokenmon.xyz/api/v1/stats/profile` with redirects disabled. The website receives only a status. A profile without one of these fields leaves it as it is. Empty names remove the association.

**Show my model mix** publishes how your tokens split across models beside your ID and nickname on the leaderboard. It is off until you turn it on, and turning it off hides it. A 202 response means the change is queued. Removing a name cannot erase copies others may have saved.


### One-time history upload

On macOS, starting the app with `--send-leaderboard-history` explicitly shares all recorded daily token totals under the currently enabled leaderboard identity, including dates before opt-in. This option takes a snapshot of the local token history. It never scans or uploads prompts. It does not move the automatic reporting start date. The ordinary launch and Send now controls keep their existing date limits.

The app signs one day at a time, newest first, with a 2.5-second pause between requests. It waits for the server to advertise all-time support before uploading dates outside the original 28-day lookback. Transport errors and rate limits retry after a minute. Changing keys, disabling sharing, quitting the app or reaching the 24-hour timeout stops the job. A later explicit retry is safe because the server keeps the maximum cumulative count per day, provider, model and key.
