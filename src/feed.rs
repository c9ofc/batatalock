use crate::{net::client, pack::Pack, steam};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Url, blocking::Client};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};
use tempfile::NamedTempFile;

const DEFAULT_URL: &str = "https://deadlockconfig.com/docs/pack/pack-data.json";
const PUBLIC_KEY: &str = include_str!("../assets/manifest-public-key.txt");
const OLDEST: u64 = 320000001;
const LIMIT: u64 = 2 * 1024 * 1024;

pub struct Loaded {
    pub pack: Pack,
    pub source: String,
    pub warning: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Signed {
    json: String,
    signature: String,
}
impl Signed {
    fn verify(&self) -> Result<Pack> {
        ensure!(
            self.json.len() as u64 <= LIMIT,
            "Pack manifest exceeds 2 MiB"
        );
        let key = STANDARD
            .decode(PUBLIC_KEY.trim())
            .context("Bad embedded verification key")?;
        let signature = STANDARD
            .decode(self.signature.trim())
            .context("Bad pack signature encoding")?;
        UnparsedPublicKey::new(&ED25519, key)
            .verify(self.json.as_bytes(), &signature)
            .map_err(|_| anyhow::anyhow!("Pack signature verification failed"))?;
        let pack = Pack::parse(&self.json)?;
        ensure!(pack.revision > 0, "Missing deployment revision");
        Ok(pack)
    }

    fn fetch(url: &str) -> Result<Self> {
        let url = Url::parse(url)?;
        ensure!(
            url.scheme() == "https"
                || (url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
            "The pack feed must use HTTPS"
        );
        ensure!(
            url.username().is_empty() && url.password().is_none() && url.fragment().is_none(),
            "Expected a direct public JSON URL"
        );
        let mut sig_url = url.clone();
        sig_url.set_path(&format!("{}.sig", url.path()));
        let http = client()?;
        Ok(Self {
            json: fetch_text(&http, url, LIMIT)?,
            signature: fetch_text(&http, sig_url, 256)?,
        })
    }
}

fn fetch_text(http: &Client, url: Url, limit: u64) -> Result<String> {
    let response = http
        .get(url)
        .timeout(Duration::from_secs(20))
        .send()?
        .error_for_status()?;
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "Unexpected HTTP status {}",
        response.status()
    );
    let mut text = String::new();
    response.take(limit + 1).read_to_string(&mut text)?;
    ensure!(
        text.len() as u64 <= limit,
        "Feed response exceeds size limit"
    );
    Ok(text)
}

pub fn verify_files(path: &Path, sig: &Path) -> Result<Pack> {
    Signed {
        json: fs::read_to_string(path)?,
        signature: fs::read_to_string(sig)?,
    }
    .verify()
}

pub fn load() -> Result<Loaded> {
    let url = env::var("BATATALOCK_FEED").unwrap_or_else(|_| DEFAULT_URL.into());
    load_url(&url, &steam::home())
}

fn acceptable(next: u64, body: &str, prior: u64, old: &str) -> Result<()> {
    ensure!(
        next >= prior,
        "Refusing older pack revision {next} (already verified {prior})"
    );
    ensure!(
        next != prior || body == old,
        "Different pack data for the same revision"
    );
    Ok(())
}

fn load_url(url: &str, home: &Path) -> Result<Loaded> {
    let path = home.join(format!("signed-{:x}.json", Sha256::digest(url)));
    let cached = fs::File::open(&path)
        .ok()
        .and_then(|file| serde_json::from_reader::<_, Signed>(file.take(LIMIT * 3)).ok())
        .and_then(|entry| {
            let pack = entry.verify().ok()?;
            (pack.revision >= OLDEST).then_some((entry, pack))
        });
    let live = Signed::fetch(url).and_then(|entry| {
        let pack = entry.verify()?;
        ensure!(
            pack.revision >= OLDEST,
            "Refusing older pack revision {}",
            pack.revision
        );
        if let Some((e, p)) = &cached {
            acceptable(pack.revision, &entry.json, p.revision, &e.json)?;
        }
        Ok((entry, pack))
    });
    match live {
        Ok((entry, pack)) => {
            if cached.as_ref().is_none_or(|(e, _)| e.json != entry.json) {
                fs::create_dir_all(home)?;
                let mut tmp = NamedTempFile::new_in(home)?;
                serde_json::to_writer(&mut tmp, &entry)?;
                tmp.flush()?;
                tmp.persist(path)?;
            }
            Ok(Loaded {
                pack,
                source: "Live feed".into(),
                warning: None,
            })
        }
        Err(e) => {
            let Some((_, pack)) = cached else {
                return Err(e);
            };
            let source = "Cached pack";
            Ok(Loaded {
                pack,
                source: source.into(),
                warning: Some(format!("{source} · Live feed unavailable. {e:#}")),
            })
        }
    }
}
