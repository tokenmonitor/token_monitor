//! Explicit consent and pseudonymous usage submissions to tokenmon.xyz.
pub mod cooldown;
pub mod handoff;
use crate::sources::HistoryAccess;
use chrono::{Days, NaiveDate, Utc};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::Path,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokenmon_core::settings::SettingsFile;
use tokenmon_core::storage::tokens::TokenRow;
use tokenmon_platform::secrets::{Vault, create_new_owner_only};
use tokenmon_ui::settings::model::ReportOutcome;
use tokio::sync::watch;
use zeroize::Zeroizing;

const MINUTES: &str = "leaderboardReportMinutes";
const ENABLED: &str = "leaderboardEnabled";
const MIX: &str = "leaderboardShowMix";
const ACCOUNT: &str = "tokenmon.leaderboard.v1";
const BACKUP: &str = "tokenmon-ed25519-v1:";
const DOMAIN: &[u8] = b"tokenmon.xyz/v1/stats\0";
pub(crate) const STANDINGS_URL: &str = "https://tokenmon.xyz/leaderboard";
const URL: &str = "https://tokenmon.xyz/api/v1/stats";
type Seed = Zeroizing<[u8; 32]>;
/// Opens a web address in the user's browser.
type Opener = Box<dyn Fn(&str) + Send + Sync>;
/// The active consent: the first UTC date that may be reported and the
/// signing key. Created by [`Board`]; tests build one with [`Consent::new`].
pub struct Consent {
    first: NaiveDate,
    key: Ed25519KeyPair,
}

impl Consent {
    /// Consent to report from `first` on, signing with the key of `seed`.
    pub fn new(seed: &[u8; 32], first: NaiveDate) -> Option<Self> {
        Some(Self {
            first,
            key: Ed25519KeyPair::from_seed_unchecked(seed).ok()?,
        })
    }
}

/// One atomic vault entry holds the key and the first permitted UTC date.
pub struct Board {
    vault: Arc<Vault>,
    settings: Arc<SettingsFile>,
    interval: watch::Sender<u64>,
    changes: watch::Sender<Option<Arc<Consent>>>,
    opener: OnceLock<Opener>,
}

/// The public ID of the key of `seed`, in full.
fn public_id(seed: &Seed) -> Option<String> {
    let key = Ed25519KeyPair::from_seed_unchecked(seed.as_ref()).ok()?;
    Some(hex::encode(key.public_key()))
}

fn valid_name(name: &str) -> bool {
    name.len() <= 24
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

fn generate() -> Option<Seed> {
    let mut seed = Seed::default();
    SystemRandom::new().fill(seed.as_mut()).ok()?;
    Some(seed)
}

fn decode(raw: &str) -> Option<Seed> {
    let mut seed = Seed::default();
    hex::decode_to_slice(raw, seed.as_mut()).ok()?;
    Some(seed)
}

fn consent(seed: &Seed, first: &str) -> Option<Arc<Consent>> {
    Some(Arc::new(Consent {
        first: first.parse().ok()?,
        key: Ed25519KeyPair::from_seed_unchecked(seed.as_ref()).ok()?,
    }))
}

impl Board {
    /// Missing or malformed entries never authorize a submission.
    pub fn open(vault: Arc<Vault>, settings: Arc<SettingsFile>) -> Self {
        let minutes = settings
            .get(MINUTES)
            .and_then(|v| v.as_u64())
            .filter(|m| matches!(m, 15 | 30))
            .unwrap_or(60);
        let this = Self {
            interval: watch::channel(minutes).0,
            vault,
            settings,
            changes: watch::channel(None).0,
            opener: OnceLock::new(),
        };
        if this.settings.get(ENABLED) == Some(Value::Bool(true))
            && let Some((seed, first)) = this.record()
        {
            this.changes.send_replace(consent(&seed, &first));
        }
        this
    }
    /// Minutes between checks for changed cumulative usage.
    pub fn minutes(&self) -> u64 {
        *self.interval.borrow()
    }

    /// Change the running timer without changing consent or resending accepted counts.
    pub fn set_minutes(&self, minutes: u64) -> bool {
        if !matches!(minutes, 15 | 30 | 60) {
            return false;
        }
        self.settings.set(MINUTES, minutes.into());
        self.interval.send_replace(minutes);
        true
    }
    fn record(&self) -> Option<(Seed, String)> {
        let raw = Zeroizing::new(self.vault.value(ACCOUNT)?);
        let (first, key) = raw.split_once(':')?;
        Some((decode(key)?, first.to_owned()))
    }
    /// Whether the user has opted in to sharing, without touching the vault.
    pub fn sharing(&self) -> bool {
        self.changes.borrow().is_some()
    }
    /// Public identifier for matching the displayed rank.
    pub fn status(&self) -> (bool, String) {
        let id = self
            .record()
            .and_then(|(seed, _)| public_id(&seed))
            .unwrap_or_default();
        (self.changes.borrow().is_some(), id)
    }
    /// Include only a public prefix, and only when sharing is enabled.
    pub fn standings_url(&self) -> String {
        let mut url = String::from(STANDINGS_URL);
        if let Some(c) = self.changes.borrow().as_ref() {
            url.push_str("#me=");
            url.push_str(&hex::encode(&c.key.public_key().as_ref()[..8]));
        }
        url
    }

    /// Prepare a signed POST directly to the profile endpoint. Removal remains possible after opting out.
    pub fn profile_request(&self, nickname: &str) -> Option<reqwest::RequestBuilder> {
        self.signed_profile(Some(nickname), None)
    }

    /// Prepare a signed change of whether the model mix is public. Hiding it
    /// remains possible after opting out. The nickname is left as it is.
    pub fn mix_request(&self, show: bool) -> Option<reqwest::RequestBuilder> {
        self.signed_profile(None, Some(show))
    }

    /// Prepare the profile sent on joining. An empty nickname leaves any
    /// published name as it is.
    pub fn join_request(&self, nickname: &str, show_mix: bool) -> Option<reqwest::RequestBuilder> {
        self.signed_profile(Some(nickname).filter(|n| !n.is_empty()), Some(show_mix))
    }

    /// Sign a profile change with the stored key. Publishing a name or the
    /// model mix needs active consent for that key; removing either does not.
    fn signed_profile(
        &self,
        nickname: Option<&str>,
        show_mix: Option<bool>,
    ) -> Option<reqwest::RequestBuilder> {
        if nickname.is_some_and(|name| !valid_name(name)) {
            return None;
        }
        let (seed, _) = self.record()?;
        let key = Ed25519KeyPair::from_seed_unchecked(seed.as_ref()).ok()?;
        let publishes = nickname.is_some_and(|name| !name.is_empty()) || show_mix == Some(true);
        if publishes
            && self.changes.borrow().as_ref()?.key.public_key().as_ref()
                != key.public_key().as_ref()
        {
            return None;
        }
        profile_post(&key, nickname, show_mix)
    }

    /// Publish or hide the model mix through `send`, which reports whether the
    /// service accepted it, and remember an accepted choice. `None` when
    /// nothing can be signed.
    pub fn change_mix<F: Future<Output = bool>>(
        self: Arc<Self>,
        show: bool,
        send: impl FnOnce(reqwest::RequestBuilder) -> F,
    ) -> Option<impl Future<Output = bool>> {
        let sent = send(self.mix_request(show)?);
        Some(async move {
            let accepted = sent.await;
            if accepted {
                self.record_mix(show);
            }
            accepted
        })
    }

    /// Whether the stats service accepted a choice to show the model mix.
    pub fn shows_mix(&self) -> bool {
        self.settings.get(MIX) == Some(Value::Bool(true))
    }

    /// Remember the model mix choice once the stats service has accepted it.
    pub fn record_mix(&self, show: bool) {
        self.settings.set(MIX, Value::Bool(show));
    }

    /// The key to join with: the stored one, else a new one that is kept only
    /// if the user joins.
    fn candidate(&self) -> Option<Seed> {
        self.record().map(|v| v.0).or_else(generate)
    }

    /// Start sharing under the key of `seed`, from today (UTC) if
    /// `include_today`, else from tomorrow. While already sharing, nothing
    /// changes.
    fn join_with(&self, seed: &Seed, include_today: bool) -> bool {
        if self.sharing() {
            return true;
        }
        let first = Utc::now().date_naive() + Days::new(u64::from(!include_today));
        self.save(seed, Some(first))
    }

    /// Set how web pages are opened. The first call wins.
    pub fn set_opener(&self, open: impl Fn(&str) + Send + Sync + 'static) {
        let _ = self.opener.set(Box::new(open));
    }

    fn open_standings(&self) {
        if let Some(open) = self.opener.get() {
            open(&self.standings_url());
        }
    }

    /// Store the key with the first date it may report, `None` for not sharing.
    fn save(&self, seed: &Seed, first: Option<NaiveDate>) -> bool {
        let enabled = first.is_some();
        let first = first.map(|date| date.to_string()).unwrap_or_default();
        let raw = Zeroizing::new(format!(
            "{first}:{}",
            Zeroizing::new(hex::encode(seed.as_ref())).as_str()
        ));
        if !self.vault.set(&raw, ACCOUNT) {
            return false;
        }
        self.settings.set(ENABLED, Value::Bool(enabled));
        self.changes.send_replace(consent(seed, &first));
        true
    }

    /// The first date of consent given in Settings: the next full UTC day.
    fn next_day(enabled: bool) -> Option<NaiveDate> {
        Utc::now().date_naive().succ_opt().filter(|_| enabled)
    }

    /// Replace the key, keeping the switch. The model mix choice belongs to the
    /// old key and is forgotten.
    fn replace_key(&self, seed: &Seed) -> bool {
        let saved = self.save(seed, Self::next_day(self.status().0));
        if saved {
            self.settings.remove(MIX);
        }
        saved
    }

    /// Change consent without backfilling days before the switch was enabled.
    pub fn enable(&self, on: bool) -> bool {
        if on == self.changes.borrow().is_some() {
            return true;
        }
        // Revoke immediately even if the secure store cannot be rewritten.
        if !on {
            self.stop();
            self.settings.remove(ENABLED);
        }
        self.candidate()
            .is_some_and(|s| self.save(&s, Self::next_day(on)))
    }
    /// Start a different identity, preserving the switch.
    pub fn rotate(&self) -> bool {
        generate().is_some_and(|s| self.replace_key(&s))
    }
    /// Export only the key into a new private file. Consent never travels.
    pub fn export(&self, path: &Path) -> bool {
        let Some((seed, _)) = self.record() else {
            return false;
        };
        let encoded = Zeroizing::new(hex::encode(seed.as_ref()));
        create_new_owner_only(path)
            .and_then(|mut f| {
                f.write_all(BACKUP.as_bytes())?;
                f.write_all(encoded.as_bytes())?;
                f.sync_all()
            })
            .is_ok()
    }
    /// Accept only a bounded TokenMon seed file.
    pub fn import(&self, path: &Path) -> bool {
        let mut raw = Zeroizing::new(String::new());
        let Ok(n) = std::fs::File::open(path).and_then(|f| f.take(128).read_to_string(&mut raw))
        else {
            return false;
        };
        n < 128
            && raw
                .trim()
                .strip_prefix(BACKUP)
                .and_then(decode)
                .is_some_and(|seed| self.replace_key(&seed))
    }
    pub(crate) fn stop(&self) {
        self.changes.send_replace(None);
    }
    /// Capture the active consent and date at click time, before spawning.
    pub fn send_today(
        &self,
        history: Arc<dyn HistoryAccess>,
    ) -> impl Future<Output = ReportOutcome> + use<> {
        let consent = self.changes.subscribe();
        let today = Utc::now().date_naive();
        async move {
            let Some(tokens) = history.tokens() else {
                return ReportOutcome::Unavailable;
            };
            manual(consent, today, handoff::ask, &tokens.rows(), deliver).await
        }
    }

    /// Explicit one-shot export. Capture consent before the background task starts.
    pub fn backfill(&self, history: Arc<dyn HistoryAccess>) -> impl Future<Output = ()> + use<> {
        let mut rx = self.changes.subscribe();
        let active = rx.borrow().clone();
        async move {
            let (Some(c), Some(tokens), Ok(client)) = (active, history.tokens(), http_client())
            else {
                tracing::warn!("leaderboard history requires enabled sharing and local usage");
                return;
            };
            let today = Utc::now().date_naive();
            let rows = tokens.rows();
            let export = upload_history(&c, &client, &rows, today, deliver, || {
                supports_history(&client)
            });
            tokio::select! {
                biased;
                _=rx.changed()=>tracing::info!("leaderboard history stopped after identity or consent change"),
                result=tokio::time::timeout(Duration::from_hours(24),export)=>{
                    if result.is_err(){tracing::warn!("leaderboard history timed out waiting for service");}
                }
            }
        }
    }

    /// Report with the real transport, and answer the website's join requests
    /// and nickname proposals, until the board is dropped.
    pub async fn run(&self, history: Arc<dyn HistoryAccess>) {
        tokio::join!(self.run_with(history, deliver), handoff::watch(self));
    }

    /// Run the consent watcher with an injected HTTP transport. Dropping the
    /// active submit future cancels pending work when the identity changes.
    pub async fn run_with<F: Future<Output = Option<reqwest::StatusCode>>>(
        &self,
        history: Arc<dyn HistoryAccess>,
        send: impl Fn(reqwest::RequestBuilder) -> F,
    ) {
        let mut rx = self.changes.subscribe();
        loop {
            let state = rx.borrow_and_update().clone();
            if let Some(c) = state {
                tokio::select! {
                    biased;
                    _ = rx.changed() => {},
                    () = submit(&c, history.as_ref(), &send,self.interval.subscribe()) => {}
                }
            } else if rx.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Group eligible UTC days into bounded requests using public model names only.
pub fn reports(
    rows: &[TokenRow],
    first: NaiveDate,
    today: NaiveDate,
) -> Vec<(NaiveDate, Vec<Value>)> {
    let earliest = today
        .checked_sub_days(chrono::Days::new(28))
        .unwrap_or(NaiveDate::MIN);
    batches(rows, first.max(earliest), today)
}

fn batches(rows: &[TokenRow], first: NaiveDate, today: NaiveDate) -> Vec<(NaiveDate, Vec<Value>)> {
    let mut days = BTreeMap::<_, BTreeMap<_, u64>>::new();
    for row in rows {
        let provider = row.provider.as_str();
        if !matches!(provider, "claude" | "cursor" | "opencode" | "openrouter")
            || row.day < first
            || row.day > today
            || row.tokens == 0
        {
            continue;
        }
        let model =
            tokenmon_provider_opencode::pricing::public_model_id(&row.model).unwrap_or("other");
        let count = days
            .entry(row.day)
            .or_default()
            .entry((provider, model))
            .or_default();
        *count = count.saturating_add(row.tokens);
    }
    let mut out = Vec::new();
    for (day, counts) in days.into_iter().rev() {
        let items: Vec<_> = counts.into_iter()
            .filter(|(_, n)| *n <= 1_000_000_000_000)
            .map(|((provider, model), tokens)| {
                json!({"provider": provider, "model": model, "tokens": tokens})
            }).collect();
        for chunk in items.chunks(64) {
            out.push((day, chunk.to_owned()));
        }
    }
    out
}

fn profile_post(
    key: &Ed25519KeyPair,
    nickname: Option<&str>,
    show_mix: Option<bool>,
) -> Option<reqwest::RequestBuilder> {
    let mut body = json!({"changed_ms":Utc::now().timestamp_millis()});
    if let Some(nickname) = nickname {
        body["nickname"] = json!(nickname);
    }
    if let Some(show) = show_mix {
        body["show_mix"] = json!(show);
    }
    let body = body.to_string();
    Some(signed_post(
        &http_client().ok()?,
        key,
        &format!("{URL}/profile"),
        b"tokenmon.xyz/v1/profile\0",
        body,
    ))
}

fn http_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
}

fn signed_post(
    client: &reqwest::Client,
    key: &Ed25519KeyPair,
    url: &str,
    domain: &[u8],
    body: String,
) -> reqwest::RequestBuilder {
    let sig = key.sign(&[domain, body.as_bytes()].concat());
    client
        .post(url)
        .header("Content-Type", "application/json")
        .header("X-TokenMon-Key", hex::encode(key.public_key()))
        .header("X-TokenMon-Signature", hex::encode(sig))
        .body(body)
}

/// Send one prepared request and report only its HTTP status, `None` when no
/// response arrived.
pub async fn deliver(request: reqwest::RequestBuilder) -> Option<reqwest::StatusCode> {
    match request.send().await {
        Ok(response) => Some(response.status()),
        Err(error) => {
            tracing::warn!(
                timeout = error.is_timeout(),
                connect = error.is_connect(),
                "leaderboard upload failed before an HTTP response"
            );
            None
        }
    }
}

fn usage_post(
    client: &reqwest::Client,
    c: &Consent,
    day: NaiveDate,
    rows: &Value,
) -> reqwest::RequestBuilder {
    let body = json!({
        "sent_at": Utc::now().timestamp(),
        "day": day,
        "version": env!("CARGO_PKG_VERSION"),
        "platform": std::env::consts::OS,
        "rows": rows
    })
    .to_string();
    signed_post(client, &c.key, URL, DOMAIN, body)
}

async fn supports_history(client: &reqwest::Client) -> bool {
    supports_history_at(client, URL).await
}

/// Whether the stats service at `endpoint` answers the all-time period, which
/// is what lets history older than the legacy window go up.
pub async fn supports_history_at(client: &reqwest::Client, endpoint: &str) -> bool {
    client
        .get(format!("{endpoint}?period=all"))
        .send()
        .await
        .is_ok_and(|response| {
            response.status().is_success()
                && response
                    .headers()
                    .get("X-TokenMon-Period")
                    .is_some_and(|v| v == "all")
        })
}

/// Newest first, one freshly signed day/batch at a time. Never advance past a
/// failed batch. The legacy Worker only accepts the current and prior 28 days,
/// so older days wait until `ready` says the service takes them.
pub async fn upload_history<
    F: Future<Output = Option<reqwest::StatusCode>>,
    G: Future<Output = bool>,
>(
    c: &Consent,
    client: &reqwest::Client,
    rows: &[TokenRow],
    today: NaiveDate,
    send: impl Fn(reqwest::RequestBuilder) -> F,
    ready: impl Fn() -> G,
) {
    let items = batches(
        rows,
        NaiveDate::from_ymd_opt(1970, 1, 1).expect("epoch"),
        today,
    );
    let total = items.len();
    tracing::info!(total, "leaderboard history started");
    let mut upgraded = false;
    for (i, (day, values)) in items.into_iter().enumerate() {
        if i != 0 {
            tokio::time::sleep(Duration::from_millis(2500)).await;
        }
        if !upgraded && (Utc::now().date_naive() - day).num_days() > 28 {
            while !ready().await {
                tracing::info!(
                    queued = i,
                    total,
                    "leaderboard history waiting for server support"
                );
                tokio::time::sleep(Duration::from_mins(5)).await;
            }
            upgraded = true;
        }
        let rows = Value::Array(values);
        loop {
            let status = send(usage_post(client, c, day, &rows)).await;
            match status {
                Some(reqwest::StatusCode::ACCEPTED) => {
                    tracing::info!(%day,queued=i+1,total,"leaderboard history queued");
                    break;
                }
                Some(code)
                    if code.is_client_error() && code != reqwest::StatusCode::TOO_MANY_REQUESTS =>
                {
                    tracing::warn!(%day,%code,queued=i,total,"leaderboard history rejected");
                    return;
                }
                _ => {
                    tracing::warn!(%day,?status,"leaderboard history retrying in one minute");
                    tokio::time::sleep(Duration::from_mins(1)).await;
                }
            }
        }
    }
    tracing::info!(total, "leaderboard history complete");
}

/// Send today's usage once, at the user's request. Days before the opt-in need
/// the extra confirmation from `confirm`; a change of consent drops the work.
pub async fn manual<F: Future<Output = Option<reqwest::StatusCode>>>(
    mut consent: watch::Receiver<Option<Arc<Consent>>>,
    today: NaiveDate,
    confirm: impl AsyncFnOnce(String) -> bool,
    rows: &[TokenRow],
    send: impl Fn(reqwest::RequestBuilder) -> F,
) -> ReportOutcome {
    let Some(active) = consent.borrow().clone() else {
        return ReportOutcome::Unavailable;
    };
    // Even on the initial opt-in day, this exception covers only this one UTC date.
    let batches = reports(rows, today, today);
    if batches.is_empty() {
        return ReportOutcome::Empty;
    }
    if today < active.first {
        tracing::info!(%today, "manual leaderboard report awaiting confirmation");
        let question =
            tokenmon_core::tr!("Share all of today’s UTC usage, including before you opted in?");
        let message = format!("tokenmon.xyz/leaderboard · {today} UTC\n\n{question}");
        let accepted = tokio::select! {
            biased;
            _=consent.changed()=>return ReportOutcome::Unavailable,
            choice=confirm(message)=>choice,
        };
        if !accepted {
            return ReportOutcome::Cancelled;
        }
        tracing::info!(%today, "manual leaderboard report confirmed");
    }
    let Ok(client) = http_client() else {
        return ReportOutcome::Unavailable;
    };
    for (day, batch) in batches {
        let request = usage_post(&client, &active, day, &Value::Array(batch));
        let status = tokio::select! {
            biased;
            _=consent.changed()=>return ReportOutcome::Unavailable,
            response=send(request)=>response,
        };
        tracing::info!(%day,?status,"manual leaderboard submission");
        match status {
            Some(reqwest::StatusCode::ACCEPTED) => {}
            Some(code) => return ReportOutcome::Rejected(code.as_u16()),
            None => return ReportOutcome::Unavailable,
        }
    }
    ReportOutcome::Queued
}

async fn submit<F: Future<Output = Option<reqwest::StatusCode>>>(
    c: &Consent,
    history: &dyn HistoryAccess,
    send: &impl Fn(reqwest::RequestBuilder) -> F,
    mut interval: watch::Receiver<u64>,
) {
    let mut sent = std::collections::BTreeSet::new();
    loop {
        let today = Utc::now().date_naive();
        if today < c.first {
            tracing::info!(first_day=%c.first,"leaderboard waiting for first eligible UTC day");
        } else if let Some(tokens) = history.tokens()
            && let Ok(client) = http_client()
        {
            let mut current = std::collections::BTreeSet::new();
            let batches = reports(&tokens.rows(), c.first, today);
            tracing::info!(first_day=%c.first,batches=batches.len(),minutes=*interval.borrow(),"leaderboard reporting check");
            for (day, rows) in batches {
                let rows = Value::Array(rows);
                let id = (day, rows.to_string());
                current.insert(id.clone());
                if sent.contains(&id) {
                    continue;
                }
                let request = usage_post(&client, c, day, &rows);
                match send(request).await {
                    Some(reqwest::StatusCode::ACCEPTED) => {
                        tracing::info!(%day,"leaderboard report queued (HTTP 202)");
                        sent.insert(id);
                    }
                    status => {
                        tracing::warn!(%day,?status,"leaderboard report not queued, will retry");
                        break;
                    }
                }
            }
            sent.retain(|id| current.contains(id));
        } else {
            tracing::warn!("leaderboard reporting unavailable: history or HTTP client missing");
        }
        let seconds = *interval.borrow_and_update() * 60;
        tokio::select! {
            ()=tokio::time::sleep(Duration::from_secs(seconds))=>{},
            _=interval.changed()=>{},
        }
    }
}

/// Request standings only on explicit refresh. Never send a seed or the full key.
pub(crate) async fn standings(id: &str) -> Option<String> {
    standings_at("https://tokenmon.xyz/api/v1/stats", id).await
}

/// Fetch and describe the standings of `id` from the stats `endpoint`.
pub async fn standings_at(endpoint: &str, id: &str) -> Option<String> {
    let id = id.get(..16)?;
    let mut res = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?
        .get(format!("{endpoint}?me={id}"))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if body.len() + chunk.len() > 128 * 1024 {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    describe(&serde_json::from_slice(&body).ok()?, id)
}

fn describe(data: &Value, id: &str) -> Option<String> {
    let rows = data.as_array()?;
    if !rows.iter().any(|r| r["id"] == id) {
        return Some(tokenmon_core::tr!("No usage data yet.").to_string());
    }
    let mut lines = Vec::new();
    for (metric, label) in [
        ("tokens", tokenmon_core::tr!("Total tokens")),
        ("peak", tokenmon_core::tr!("Busiest day")),
        ("days", tokenmon_core::tr!("Active days")),
    ] {
        let row = rows
            .iter()
            .find(|r| r["id"] == id && r["metric"] == metric)?;
        let place = row["place"].as_u64()?;
        let count = row["participants"].as_u64()?;
        let below = row["below"].as_u64()?;
        if place == 0 || place > count || below > count - place || count > u64::from(u32::MAX) {
            return None;
        }
        let pct = if count == 1 {
            String::from("—")
        } else {
            ((100 * below + (count - 1) / 2) / (count - 1)).to_string()
        };
        lines.push(format!(
            "{label}   #{place}/{count} · {} {pct}",
            tokenmon_core::tr!("Percentile")
        ));
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::{
        Arc, Consent, Ed25519KeyPair, ReportOutcome, TokenRow, Utc, describe, json, manual, watch,
    };
    use reqwest::StatusCode;

    #[tokio::test]
    async fn manual_report_respects_consent_and_utc_date() {
        let today = Utc::now().date_naive();
        let row = |day| TokenRow {
            day,
            provider: tokenmon_core::ProviderId::Claude,
            model: "private".into(),
            tokens: 42,
        };
        let rows = [row(today.pred_opt().expect("yesterday")), row(today)];
        let consent = |first| {
            Some(Arc::new(Consent {
                first,
                key: Ed25519KeyPair::from_seed_unchecked(&[42; 32]).expect("seed"),
            }))
        };
        let (tx, _) = watch::channel(None);
        let never = |_: reqwest::RequestBuilder| async { panic!("unexpected send") };
        assert_eq!(
            manual(tx.subscribe(), today, async |_| true, &rows, never).await,
            ReportOutcome::Unavailable
        );
        tx.send_replace(consent(today.succ_opt().expect("tomorrow")));
        assert_eq!(
            manual(tx.subscribe(), today, async |_| false, &rows, never).await,
            ReportOutcome::Cancelled
        );
        let accepted = |request: reqwest::RequestBuilder| {
            let req = request.build().expect("POST");
            assert_eq!(req.url().as_str(), "https://tokenmon.xyz/api/v1/stats");
            let bytes = req.body().and_then(reqwest::Body::as_bytes).expect("body");
            let body: serde_json::Value = serde_json::from_slice(bytes).expect("json");
            assert_eq!(body["day"], today.to_string());
            assert_eq!(
                body["rows"],
                json!([{"provider":"claude","model":"other","tokens":42}])
            );
            let key = hex::decode(req.headers()["X-TokenMon-Key"].as_bytes()).expect("public");
            let sig =
                hex::decode(req.headers()["X-TokenMon-Signature"].as_bytes()).expect("signature");
            ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
                .verify(&[super::DOMAIN, bytes].concat(), &sig)
                .expect("valid signature");
            async { Some(StatusCode::ACCEPTED) }
        };
        assert_eq!(
            manual(tx.subscribe(), today, async |_| true, &rows, accepted).await,
            ReportOutcome::Queued
        );
        assert_eq!(
            manual(tx.subscribe(), today, async |_| false, &rows, never).await,
            ReportOutcome::Cancelled
        );
        let pending = tx.subscribe();
        let outcome = manual(
            pending,
            today,
            async |message: String| {
                assert!(message.contains("tokenmon.xyz/leaderboard"));
                tx.send_replace(consent(today));
                true
            },
            &rows,
            never,
        )
        .await;
        assert_eq!(outcome, ReportOutcome::Unavailable);
        assert_eq!(
            manual(tx.subscribe(), today, async |_| false, &rows[..1], never).await,
            ReportOutcome::Empty
        );
        assert_eq!(
            manual(tx.subscribe(), today, async |_| false, &rows, accepted).await,
            ReportOutcome::Queued
        );
        for (response, result) in [
            (None, ReportOutcome::Unavailable),
            (
                Some(StatusCode::TOO_MANY_REQUESTS),
                ReportOutcome::Rejected(429),
            ),
        ] {
            assert_eq!(
                manual(
                    tx.subscribe(),
                    today,
                    async |_| false,
                    &rows,
                    |_| async { response }
                )
                .await,
                result
            );
        }
        let rx = tx.subscribe();
        tx.send_replace(consent(today));
        assert_eq!(
            manual(rx, today, async |_| true, &rows, |_| std::future::pending()).await,
            ReportOutcome::Unavailable
        );
    }

    #[tokio::test(start_paused = true)]
    async fn history_waits_retries_and_excludes_future_days() {
        use std::cell::{Cell, RefCell};
        let today = Utc::now().date_naive();
        let c = Consent {
            first: today,
            key: Ed25519KeyPair::from_seed_unchecked(&[3; 32]).expect("key"),
        };
        let old = today - chrono::Days::new(90);
        let rows = [today, old, today + chrono::Days::new(1)].map(|day| TokenRow {
            day,
            provider: tokenmon_core::ProviderId::Claude,
            model: "private".into(),
            tokens: 123,
        });
        let attempts = RefCell::new(Vec::new());
        let probes = Cell::new(0);
        super::upload_history(
            &c,
            &super::http_client().expect("client"),
            &rows,
            today,
            |request| {
                let req = request.build().expect("request");
                let body: serde_json::Value = serde_json::from_slice(
                    req.body().and_then(reqwest::Body::as_bytes).expect("body"),
                )
                .expect("json");
                assert_eq!(body["rows"][0]["model"], "other");
                attempts
                    .borrow_mut()
                    .push(body["day"].as_str().expect("date").to_owned());
                std::future::ready(Some(if attempts.borrow().len() == 2 {
                    StatusCode::TOO_MANY_REQUESTS
                } else {
                    StatusCode::ACCEPTED
                }))
            },
            || {
                probes.set(probes.get() + 1);
                std::future::ready(probes.get() >= 2)
            },
        )
        .await;
        assert_eq!(
            attempts.into_inner(),
            [today.to_string(), old.to_string(), old.to_string()]
        );
        assert_eq!(probes.get(), 2);
    }

    #[test]
    fn standings_match_id_and_handle_ties() {
        let mut rows = json!([]);
        for metric in ["tokens", "peak", "days"] {
            rows.as_array_mut()
                .expect("array")
                .push(json!({"id":"mine","metric":metric,"place":2,"below":2,"participants":5}));
        }
        let result = describe(&rows, "mine").expect("valid");
        assert_eq!(result.matches("#2/5").count(), 3);
        assert_eq!(result.matches("50").count(), 3);
        assert!(!describe(&rows, "other").expect("empty").contains('#'));
        rows[0]["below"] = json!(5);
        assert!(describe(&rows, "mine").is_none());
    }
}
