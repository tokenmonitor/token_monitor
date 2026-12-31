# TokenMon for iPhone, version 1

Status: in progress on `feat/iphone-app`, paused on 2026-12-31. Items marked **done** are in the code and reviewed; the rest is not built. The code decides where it and this file disagree.

## Goals

- The menu bar panel's pages on an iPhone, looking and counting as the Mac does, with Home Screen and Lock Screen widgets.
- The Mac's usage history on the phone, through the user's own iCloud Drive, encrypted.
- Everything works on a free Apple developer account: no CloudKit, TestFlight or App Store.

## Scope

| Part | State |
|---|---|
| Claude, Grok, ChatGPT and OpenRouter pages, All, Settings, alerts | **done** |
| Widgets: small, medium, large and Lock Screen | **done** |
| Sync: file, key, joining, pairing code, writer, sign-in marks, the phone's reading log | **done** |
| Sync: the Mac's background task and Settings section | step 2 |
| Sync: the phone's screens and the joined pages | step 3 |
| Sync: test with real figures | step 4 |
| Shared Grok pool, Grok Bot and Grok Build pages | step 5 |
| OpenCode page | step 6 |
| Translations | step 7 |

Not in version 1: writing from the phone to the Mac, sync for Windows and Linux, sync of ChatGPT, OpenCode's local history, Gemini.

## Rules for every step

- **G1** Rust decides every figure and word that the desktop already decides; Swift draws. A desktop rule the phone needs is moved to shared code in its own commit, with the desktop's tests unedited, and never copied.
- **G2** Before a screen is shown to the maintainer, each shared element's size, radius, order and colour is listed beside the Mac's with file and line.
- **G3** The full local gate and GitHub's checks pass before a step is called finished.
- **G4** The maintainer approves each of these every time: a merge, an install on a phone, running a test build in place of the installed Mac app, writing to a real iCloud Drive folder, a release.

## Step 1: finish what is written

- **R1** `fix/reset-day-bar` gives the reset day its bar until the reset. Run the full gate and open its own PR against `master`. Once merged there, merge `master` into `feat/iphone-app`; do not copy the change.
- **R2** Run the full gate on the sync commits that are only local on `feat/iphone-app`, then push.

## Sync design

These hold for steps 2 to 4. The core is in `common/crates/tokenmon-core/src/history_sync/`, the Mac's key and marks in `common/crates/tokenmon-app/src/sync.rs`, and the phone's log in `ios/crates/tokenmon-ios/src/reading_log.rs`.

- **S1** (done) Only the Mac writes: one file for each key, `TokenMon/history-<key id>.tmsync` in iCloud Drive, sealed with AES-256-GCM. The writer deletes only its own file and its own leftover staging files, never the folder.
- **S2** (done) The file holds, for Claude and Grok: up to 30 days of totals and hours, the last reading, an account code where the account is known, a random sign-in mark, and for Claude the share of each model family. It also holds the month's spend of each provider. It holds no token, name, address, project, path, prompt or token count.
- **S3** (done) The phone takes the Mac's days up to the Mac's last reading and counts on from it with its own log. Two totals are never added. A newer file replaces what the phone worked out meanwhile.
- **S4** (done) Histories are joined only for one account. Equal account codes join, different ones never do. Where a code is missing the user is asked, and the answer holds until either device signs in again.
- **S5** (done) With the shared Grok pool on, the file carries Grok Bot's fractions and says so (`pooled`), and the join allows for the phone's whole percents.
- **S6** Sync is off by default. Turning it on makes the key; turning it off removes the key and offers to delete the file.

## Step 2: the Mac

- **R3** A background task builds the history from what the Mac draws and offers it to the writer. Changed figures are written at most once a minute; turning sync on, a sign-in change and quitting write at once.
- **R4** Grok's days and hours come from the source the panel draws: Grok Bot's stores with the shared pool on, Grok's own history and hours with it off. Hours are today's only, taken from the Overview chart's path. Claude's account code is made from the organisation of the fetch that gave the reading, which is stored nowhere new.
- **R5** The task never runs on the UI thread, since iCloud may have to download the file before it can be read. WHEN iCloud is slow or offline THEN the app stays usable and quits without waiting for it.
- **R6** Settings > Data has a section "iPhone" with the switch "Sync with iPhone", the time of the last change and "Pair iPhone". It shows on macOS only; Windows and Linux still build the shared code.
- **R7** "Pair iPhone" shows the pairing code as a QR code. It hides after two minutes, on close and when the window loses focus. It has no copy button and is never logged. The QR encoder is a new dependency (`qrcodegen`) in the crate that draws it, if `cargo deny` accepts it.
- **R8** WHEN iCloud Drive is off THEN the section says so and nothing is written. WHEN the key cannot be saved or removed THEN the switch shows the true state.
- **R9** Turning off asks: "Turn off and delete the file", "Turn off" or "Cancel".

Tests: a temporary folder stands for iCloud Drive. Cover no drive, no `TokenMon` folder, sync off, unchanged figures, a refused write, a slow read, the pool on and off, and a Mac store written, read and joined against one device fed every reading.

## Step 3: the phone

- **R10** Settings > "Sync with your Mac" explains the steps, scans the code, and has the user choose the `TokenMon` folder once. The key is kept in the Keychain on this device only. The camera is asked for only when scanning.
- **R11** The file is read when the app opens and on pull to refresh, and again a few seconds later, because the first read after opening can return an older copy. The last good file is kept, sealed.
- **R12** The same-account question is asked for a provider only once the phone has a reading of it, and says when the weekly reset times differ. The answer can be changed in Settings.
- **R13** The screen shows "Synced" and "Last change on your Mac" in the device's time format, or one of: waiting for the Mac, damaged file, another pairing, update TokenMon, check the date and time. An old file with unchanged figures is not a fault.
- **R14** The budget bars, "Usage today", the widgets, Claude's model split and "Top providers this month" use the joined history. A provider the phone is not signed in to is marked as from the Mac. The split goes when its week ends, and the spend when the month does.
- **R15** "Unpair" removes the key, the folder access, the file's copy and the answers. The phone's own history stays.

Tests: every reading error, the question's three answers, a sign-in after a yes, unpairing, and the joined pages against the Mac's for the same readings.

## Step 4: test with real figures

- **R16** A test build of the Mac app runs in place of the installed one, after the maintainer agrees and with its data backed up. Check: no unexpected macOS question, the folder made when it is missing, the pairing, each day's bar and today's hours beside the Mac, the phone offline, the Mac asleep, a restart of both, and turning sync off with and without deleting the file.
- **R17** The one-off copy of the Mac's history on the phone gives no double counting once the sync takes over.

Known limits: new history is sure to arrive only when the app is opened, and widgets can lag until then. Grok's joined bars can differ from the Mac's after rare corrections until the next file.

## Step 5: shared Grok pool, Grok Bot and Grok Build

- **R18** One Cursor sign-in serves both pages, with its own cookie store. The account row says that Grok Bot uses it, and signing out ends both.
- **R19** Whether the pool is shared is detected after a refresh, not set by hand. Three states, each tested: not known yet (Grok as now), shared (one Grok card, reset and alert), and not shared (Grok Bot as its own tab).
- **R20** The pool's rules stay in one place: the bridge gathers the inputs of `pool_reading`, `pool_tab` and `pool_build` and writes no rule or sum again. Provider switches must keep the pool's own tab list.
- **R21** WHEN the Cursor sign-in ends THEN Grok's figures stay and say what is missing.
- **R22** Grok Bot then joins the phone's reading log and, if it needs its own history, the sync file.

The split on Grok's All card is done and needs no Cursor sign-in, since grok.com reports it.

## Step 6: OpenCode

- **R23** A web sign-in with the shared OpenCode rules, keeping the workspace of the page the user lands on. The phone has no local OpenCode database, so the page shows the console's figures only, and a failure as an error, not an estimate. OpenCode signs in with GitHub or Google only, and Google refuses embedded web views.
- **R24** Unless someone with an account tries it, it is reported as tested with sample data only. The same holds for ChatGPT and OpenRouter.

## Step 7: translations and finish

- **R25** The app's and widgets' own words are in every language the desktop has, reusing its catalogue where the text is the same, with a check that none is missing. Longer languages and large text sizes are checked for wrapping and cut-off text.
- **R26** `ios/README.md`, the changelog and the privacy text describe the sync.
- **R27** The maintainer tries the finished app, then PR #117 leaves draft and is merged.

## Free Apple account

- A build opens for seven days. Installing again has so far reused the same end date; a renewal is untested. The likely way is to remove this Mac's cached profiles for the two app ids and build again.
- With a paid membership: a new signing team, TestFlight, a privacy manifest and Apple's review, where a provider's terms may matter. The iCloud Drive file can stay as it is.
