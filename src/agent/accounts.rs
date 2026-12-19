use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::{
    oauth,
    provider::{Connection, Provider, compatible_endpoint},
    runtime,
};

const SERVICE: &str = "sh.autoschematic.batik.agent";

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    host: String,
    keys: BTreeMap<Provider, String>,
    compatible_base: Option<String>,
    claude_login: bool,
    claude_linked: bool,
    pub profiles: BTreeMap<String, Profile>,
    pub active: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Profile {
    pub subject: String,
    pub email: Option<String>,
    pub connected: bool,
}

#[derive(Clone)]
pub enum Access {
    Environment(Option<String>),
    Stored(String),
    ClaudeCli(PathBuf),
    ChatGpt { directory: PathBuf, client: String },
}

impl Access {
    pub async fn token(&self, http: &reqwest::Client) -> Result<Option<String>> {
        match self {
            Self::ClaudeCli(directory) => Ok(Some(super::claude::token(directory).await?)),
            Self::Environment(key) => Ok(key.clone()),
            Self::Stored(id) => {
                Ok(Some(secret(id.clone()).await?.context(
                    "The saved API key is missing. Connect the provider again.",
                )?))
            }
            Self::ChatGpt { directory, client } => {
                Ok(Some(oauth::access(http, directory, client).await?))
            }
        }
    }
}

impl Settings {
    fn file(directory: &Path) -> PathBuf {
        directory.join("agent-accounts.json")
    }

    pub(super) fn load(directory: &Path) -> Result<Self> {
        match File::open(Self::file(directory)) {
            Ok(file) => {
                Ok(serde_json::from_reader(file).context("Reading Batik provider settings")?)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn update<T>(directory: &Path, change: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        fs::create_dir_all(directory)?;
        let _lock = lock(directory, "accounts")?;
        let mut settings = Self::load(directory)?;
        let result = change(&mut settings)?;
        let mut tmp = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(tmp.as_file_mut(), &settings)?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        tmp.persist(Self::file(directory))?;
        Ok(result)
    }

    pub fn host(directory: &Path) -> Result<String> {
        Self::update(directory, |settings| {
            if settings.host.is_empty() {
                settings.host = oauth::host_id()?;
            }
            Ok(settings.host.clone())
        })
    }

    pub fn base(&self) -> Option<String> {
        self.compatible_base
            .clone()
            .or_else(|| std::env::var("BATIK_COMPATIBLE_BASE_URL").ok())
    }

    pub fn access(&self, provider: Provider, directory: &Path) -> Result<Access> {
        if provider == Provider::Anthropic && self.claude_login {
            return Ok(Access::ClaudeCli(directory.into()));
        }
        if provider == Provider::OpenAi
            && let Some(client) = &self.active
        {
            ensure!(
                self.profiles.get(client).is_some_and(|p| p.connected),
                "Sign in to this ChatGPT account again"
            );
            return Ok(Access::ChatGpt {
                directory: directory.into(),
                client: client.clone(),
            });
        }
        if let Some(id) = self.keys.get(&provider) {
            return Ok(Access::Stored(id.clone()));
        }
        // Environment credentials belong only to the endpoint supplied by that environment.
        let key = if provider == Provider::Compatible && self.compatible_base.is_some() {
            None
        } else {
            provider.key()
        };
        ensure!(
            provider == Provider::Compatible || key.is_some(),
            "Connect {} in Agent settings",
            provider.label()
        );
        Ok(Access::Environment(key))
    }

    pub fn ready(&self, p: Provider) -> bool {
        if p == Provider::Compatible {
            return self.base().is_some();
        }
        (p == Provider::Anthropic && self.claude_login)
            || self.keys.contains_key(&p)
            || p.key().is_some()
            || (p == Provider::OpenAi
                && self
                    .active
                    .as_ref()
                    .is_some_and(|id| self.profiles.get(id).is_some_and(|p| p.connected)))
    }
}

// The lock lives across token refresh and keyring replacement, including across Batik processes.
pub fn lock(directory: &Path, name: &str) -> Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join(format!("agent-{name}.lock")))?;
    file.try_lock()
        .context("Another Batik window is updating these settings. Try again shortly.")?;
    Ok(file)
}

pub async fn secret(id: String) -> Result<Option<String>> {
    tokio::task::spawn_blocking(move || -> Result<Option<String>> {
        match keyring::Entry::new(SERVICE, &id)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.into()),
        }
    })
    .await?
    .context("Reading the desktop credential store")
}

pub async fn store_secret(id: String, value: Option<String>) -> Result<()> {
    tokio::task::spawn_blocking(move || -> Result<()> {
        let entry = keyring::Entry::new(SERVICE, &id)?;
        if let Some(value) = value {
            entry.set_password(&value)?;
        } else {
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    })
    .await?
    .context("Updating the desktop credential store")
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    ClaudeLogin,
    UseClaudeLogin,
    ClaudeLogout,
    SaveKey {
        provider: Provider,
        key: String,
        base: Option<String>,
    },
    ForgetKey {
        provider: Provider,
    },
    SignIn {
        client: Option<String>,
    },
    SignOut {
        client: String,
    },
    UseAccount {
        client: Option<String>,
    },
    Models {
        provider: Provider,
    },
}

type Catalog = (Provider, Vec<Value>);
type Outcome = (Option<Catalog>, String);

pub enum Event {
    Browser(String),
    Finished(Result<Outcome>),
}

pub struct Accounts {
    pub directory: PathBuf,
    pub settings: Settings,
    pub models: BTreeMap<Provider, Vec<Value>>,
    job: Option<Receiver<Event>>,
    cancellation: Option<oneshot::Sender<()>>,
    pub changing: bool,
    pub message: String,
}

impl Accounts {
    pub fn open(directory: &Path) -> Result<Self> {
        Ok(Self {
            directory: directory.into(),
            settings: Settings::load(directory)?,
            models: BTreeMap::new(),
            job: None,
            cancellation: None,
            changing: false,
            message: String::new(),
        })
    }

    pub fn discover(&mut self, provider: Provider) {
        if self.settings.ready(provider)
            && self.job.is_none()
            && !self.models.contains_key(&provider)
        {
            let _ = self.start(Operation::Models { provider });
        }
    }

    pub fn view(&self) -> Value {
        json!({"busy":self.job.is_some(),"claude_login":self.settings.claude_login,"claude_linked":self.settings.claude_linked,"cancellable":self.cancellation.as_ref().is_some_and(|c|!c.is_closed()),"saved_base":self.settings.compatible_base.is_some(),"message":self.message,"active":self.settings.active,"profiles":self.settings.profiles,
            "base":self.settings.base(),"stored":self.settings.keys.keys().collect::<Vec<_>>()})
    }

    pub fn start(&mut self, op: Operation) -> Result<()> {
        ensure!(
            self.job.is_none(),
            "A provider connection is already in progress"
        );
        let (send, receive) = channel();
        let directory = self.directory.clone();
        let runtime = runtime()?;
        self.changing = !matches!(op, Operation::Models { .. });
        let cancel = if matches!(op, Operation::SignIn { .. } | Operation::ClaudeLogin) {
            let (tx, rx) = oneshot::channel();
            self.cancellation = Some(tx);
            Some(rx)
        } else {
            None
        };
        runtime.spawn(async move {
            let result = perform(&directory, op, &send, cancel).await;
            let _ = send.send(Event::Finished(result));
        });
        self.job = Some(receive);
        self.message.clear();
        Ok(())
    }

    pub fn cancel(&mut self) {
        if let Some(signal) = self.cancellation.take() {
            let _ = signal.send(());
        }
    }

    pub fn poll(&mut self) -> Option<Option<String>> {
        let receive = self.job.as_ref()?;
        match receive.try_recv() {
            Ok(Event::Browser(url)) => {
                self.message = "Complete sign-in in your browser.".into();
                Some(Some(url))
            }
            result => {
                let finished = match result {
                    Ok(Event::Finished(result)) => result,
                    Err(TryRecvError::Empty) => return None,
                    _ => Err(anyhow::anyhow!("The provider connection stopped")),
                };
                self.job = None;
                self.cancellation = None;
                self.changing = false;
                self.message = match Settings::load(&self.directory) {
                    Ok(updated) => {
                        self.settings = updated;
                        match finished {
                            Ok((models, message)) => {
                                if let Some((p, rows)) = models {
                                    self.models.insert(p, rows);
                                }
                                message
                            }
                            Err(error) => format!("{error:#}"),
                        }
                    }
                    Err(error) => format!("{error:#}"),
                };
                Some(None)
            }
        }
    }
}

async fn perform(
    directory: &Path,
    op: Operation,
    events: &Sender<Event>,
    cancel: Option<oneshot::Receiver<()>>,
) -> Result<Outcome> {
    let settings = Settings::load(directory)?;
    let provider = match op {
        Operation::ClaudeLogin => {
            super::claude::login(directory, cancel.context("Missing sign-in cancellation")?)
                .await?;
            Settings::update(directory, |s| {
                s.claude_login = true;
                s.claude_linked = true;
                Ok(())
            })?;
            Provider::Anthropic
        }
        Operation::UseClaudeLogin => {
            Settings::update(directory, |s| {
                ensure!(s.claude_linked, "Sign in to Claude Console first");
                s.claude_login = true;
                Ok(())
            })?;
            Provider::Anthropic
        }
        Operation::ClaudeLogout => {
            super::claude::logout(directory).await?;
            Settings::update(directory, |s| {
                s.claude_login = false;
                s.claude_linked = false;
                Ok(())
            })?;
            return Ok((
                Some((Provider::Anthropic, Vec::new())),
                "Signed out of Claude Console.".into(),
            ));
        }
        Operation::Models { provider } => provider,
        Operation::SignIn { client } => {
            oauth::sign_in(
                directory,
                &settings,
                client.as_deref(),
                events,
                cancel.context("Missing sign-in cancellation")?,
            )
            .await?;
            Provider::OpenAi
        }
        Operation::SignOut { client } => {
            let message = oauth::sign_out(directory, &settings, &client).await?;
            return Ok((Some((Provider::OpenAi, Vec::new())), message));
        }
        Operation::UseAccount { client } => {
            Settings::update(directory, |s| {
                ensure!(
                    client
                        .as_ref()
                        .is_none_or(|id| s.profiles.get(id).is_some_and(|p| p.connected)),
                    "Sign in to the selected account"
                );
                s.active = client;
                Ok(())
            })?;
            Provider::OpenAi
        }
        Operation::SaveKey {
            provider,
            key,
            base,
        } => {
            let key = key.trim();
            ensure!(
                key.len() <= 16384 && !key.chars().any(char::is_control),
                "Enter a valid API key"
            );
            let base = if provider == Provider::Compatible {
                let base = base.context("Enter an API base URL")?;
                compatible_endpoint(base.trim())?;
                Some(base.trim().to_owned())
            } else {
                ensure!(!key.is_empty(), "Enter an API key");
                None
            };
            // A new credential is published only after the keyring write succeeds.
            let id = format!("api-{}", oauth::random()?);
            if !key.is_empty() {
                store_secret(id.clone(), Some(key.into())).await?;
            }
            let published = Settings::update(directory, |s| {
                if provider == Provider::Anthropic {
                    s.claude_login = false;
                }
                if provider == Provider::OpenAi {
                    s.active = None;
                }
                if provider == Provider::Compatible {
                    s.compatible_base = base;
                }
                let old = s.keys.remove(&provider);
                if !key.is_empty() {
                    s.keys.insert(provider, id.clone());
                }
                Ok(old)
            });
            let old = match published {
                Ok(old) => old,
                Err(error) => {
                    if !key.is_empty() {
                        store_secret(id, None).await?;
                    }
                    return Err(error);
                }
            };
            if let Some(old) = old {
                store_secret(old, None).await?;
            }
            provider
        }
        Operation::ForgetKey { provider } => {
            let old = settings.keys.get(&provider);
            if let Some(id) = old {
                store_secret(id.clone(), None).await?;
            }
            Settings::update(directory, |s| {
                ensure!(
                    s.keys.get(&provider) == old,
                    "The saved provider connection changed in another Batik window"
                );
                if provider == Provider::Compatible {
                    s.compatible_base = None;
                }
                s.keys.remove(&provider);
                Ok(())
            })?;
            return Ok((
                Some((provider, Vec::new())),
                "Saved connection removed.".into(),
            ));
        }
    };
    let settings = Settings::load(directory)?;
    if !settings.ready(provider) {
        return Ok((
            Some((provider, Vec::new())),
            "Choose a provider credential.".into(),
        ));
    }
    let connection = Connection::new(provider, "catalog", &settings, directory)?;
    match connection.models().await {
        Ok(models) => Ok((Some((provider, models)), "Model list updated.".into())),
        Err(error) => Ok((
            Some((provider, Vec::new())),
            format!("Model discovery failed. {error:#}"),
        )),
    }
}
