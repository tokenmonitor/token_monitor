//! Explicit consent and pseudonymous usage submissions to tokenmon.xyz.
use crate::sources::HistoryAccess;
use chrono::{NaiveDate, Utc};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokenmon_core::settings::SettingsFile;
use tokenmon_core::storage::tokens::TokenRow;
use tokenmon_platform::secrets::{Vault, create_new_owner_only};
use tokio::sync::watch;
use zeroize::Zeroizing;

const ENABLED: &str = "leaderboardEnabled";
const ACCOUNT: &str = "tokenmon.leaderboard.v1";
const BACKUP: &str = "tokenmon-ed25519-v1:";
const DOMAIN: &[u8] = b"tokenmon.xyz/v1/stats\0";
const URL: &str = "https://tokenmon.xyz/api/v1/stats";
type Seed = Zeroizing<[u8; 32]>;
struct Consent {
    first: NaiveDate,
    key: Ed25519KeyPair,
}

/// One atomic vault entry holds the key and the first permitted UTC date.
pub struct Board {
    vault: Arc<Vault>,
    settings: Arc<SettingsFile>,
    changes: watch::Sender<Option<Arc<Consent>>>,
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
        let this = Self {
            vault,
            settings,
            changes: watch::channel(None).0,
        };
        if this.settings.get(ENABLED) == Some(Value::Bool(true))
            && let Some((seed, first)) = this.record()
        {
            this.changes.send_replace(consent(&seed, &first));
        }
        this
    }
    fn record(&self) -> Option<(Seed, String)> {
        let raw = Zeroizing::new(self.vault.value(ACCOUNT)?);
        let (first, key) = raw.split_once(':')?;
        Some((decode(key)?, first.to_owned()))
    }
    /// Public identifier for matching the displayed rank.
    pub fn status(&self) -> (bool, String) {
        let id = self
            .record()
            .and_then(|(seed, _)| Ed25519KeyPair::from_seed_unchecked(seed.as_ref()).ok())
            .map(|key| hex::encode(key.public_key()))
            .unwrap_or_default();
        (self.changes.borrow().is_some(), id)
    }
    fn save(&self, seed: &Seed, enabled: bool) -> bool {
        let first = if enabled {
            (Utc::now().date_naive() + chrono::Days::new(1)).to_string()
        } else {
            String::new()
        };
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
        let seed = self.record().map(|v| v.0).or_else(generate);
        seed.is_some_and(|s| self.save(&s, on))
    }
    /// Start a different identity, preserving the switch.
    pub fn rotate(&self) -> bool {
        generate().is_some_and(|s| self.save(&s, self.status().0))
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
                .is_some_and(|seed| self.save(&seed, self.status().0))
    }
    pub(crate) fn stop(&self) {
        self.changes.send_replace(None);
    }
    pub(crate) async fn run(&self, history: Arc<dyn HistoryAccess>) {
        self.run_with(history, |request| async move {
            request.send().await.ok().map(|r| r.status())
        })
        .await;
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
                    () = submit(&c, history.as_ref(), &send) => {}
                }
            } else if rx.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Group complete days into bounded requests using public model names only.
pub fn reports(
    rows: &[TokenRow],
    first: NaiveDate,
    today: NaiveDate,
) -> Vec<(NaiveDate, Vec<Value>)> {
    let mut days = BTreeMap::<_, BTreeMap<_, u64>>::new();
    for row in rows {
        let provider = row.provider.as_str();
        if !matches!(provider, "claude" | "cursor" | "opencode" | "openrouter")
            || row.day < first
            || !(1..=28).contains(&(today - row.day).num_days())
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

async fn submit<F: Future<Output = Option<reqwest::StatusCode>>>(
    c: &Consent,
    history: &dyn HistoryAccess,
    send: &impl Fn(reqwest::RequestBuilder) -> F,
) {
    let mut sent = std::collections::BTreeSet::new();
    loop {
        let today = Utc::now().date_naive();
        if today > c.first
            && let Some(tokens) = history.tokens()
            && let Ok(client) = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(15))
                .build()
        {
            let mut current = std::collections::BTreeSet::new();
            for (day, rows) in reports(&tokens.rows(), c.first, today) {
                let rows = Value::Array(rows);
                let id = (day, rows.to_string());
                current.insert(id.clone());
                if sent.contains(&id) {
                    continue;
                }
                let body = json!({
                    "sent_at": Utc::now().timestamp(),
                    "day": day,
                    "version": env!("CARGO_PKG_VERSION"),
                    "platform": std::env::consts::OS,
                    "rows": rows
                })
                .to_string();
                let sig = c.key.sign(&[DOMAIN, body.as_bytes()].concat());
                let request = client
                    .post(URL)
                    .header("Content-Type", "application/json")
                    .header("X-TokenMon-Key", hex::encode(c.key.public_key()))
                    .header("X-TokenMon-Signature", hex::encode(sig))
                    .body(body);
                if send(request).await == Some(reqwest::StatusCode::ACCEPTED) {
                    sent.insert(id);
                } else {
                    break;
                }
            }
            sent.retain(|id| current.contains(id));
        }
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
}
