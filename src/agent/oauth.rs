use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use reqwest::Client;
use ring::{
    aead, digest,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::timeout,
};
use url::Url;

use super::accounts::{Event, Profile, Settings, lock, secret, store_secret};

const ISSUER: &str = "https://auth.openai.com";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const RESOURCE: &str = "https://api.openai.com/v1";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const DYNAMIC: &str = "dynamic_agent_client";

fn bytes<const N: usize>() -> Result<[u8; N]> {
    let mut value = [0; N];
    SystemRandom::new()
        .fill(&mut value)
        .map_err(|_| anyhow::anyhow!("System randomness unavailable"))?;
    Ok(value)
}

pub fn random() -> Result<String> {
    Ok(URL_SAFE_NO_PAD.encode(bytes::<32>()?))
}

pub fn host_id() -> Result<String> {
    let mut id = bytes::<16>()?;
    id[6] = (id[6] & 0x0f) | 0x40;
    id[8] = (id[8] & 0x3f) | 0x80;
    let hex = id.iter().map(|b| format!("{b:02x}")).collect::<String>();
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

fn http() -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Deserialize, Serialize)]
struct SessionTokens {
    access_token: String,
    refresh_token: String,
    expiry: u64,
    scope: String,
}

#[derive(Deserialize)]
struct Grant {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    token_type: String,
    scope: Option<String>,
    expires_in: u64,
}

impl Grant {
    fn tokens(self, previous: Option<SessionTokens>) -> Result<SessionTokens> {
        ensure!(
            self.token_type.eq_ignore_ascii_case("bearer")
                && !self.access_token.is_empty()
                && self.expires_in > 0,
            "Invalid ChatGPT token response"
        );
        let scope = self
            .scope
            .or_else(|| previous.as_ref().map(|p| p.scope.clone()))
            .context("Missing ChatGPT grant scopes")?;
        ensure!(
            ["chatgpt.tokens.use.direct", "resource.invoke"]
                .iter()
                .all(|needed| scope.split_whitespace().any(|v| v == *needed)),
            "Enable ChatGPT plan usage during sign-in"
        );
        let refresh_token = self
            .refresh_token
            .or_else(|| previous.map(|p| p.refresh_token))
            .filter(|s| !s.is_empty())
            .context("ChatGPT did not issue a renewable session")?;
        Ok(SessionTokens {
            access_token: self.access_token,
            refresh_token,
            scope,
            expiry: now().saturating_add(self.expires_in),
        })
    }
}

async fn grant(http: &Client, form: &[(&str, &str)]) -> Result<Grant> {
    let response = http.post(TOKEN).form(form).send().await?;
    ensure!(
        response.status().is_success(),
        "ChatGPT credential exchange failed ({}). Sign in again.",
        response.status()
    );
    Ok(response.json().await?)
}

fn store_id(client: &str) -> String {
    format!("chatgpt-{client}")
}

// OAuth records can exceed Windows Credential Manager’s maximum secret size. Keep a
// per-registration encryption key in the OS vault and replace the sealed token set atomically.
fn token_file(directory: &Path, client: &str) -> Result<PathBuf> {
    Ok(directory.join(format!("chatgpt-{}.session", crate::map::stamp(client)?)))
}

async fn vault_key(client: &str, create: bool) -> Result<aead::LessSafeKey> {
    let id = store_id(client);
    let material = match secret(id.clone()).await? {
        Some(value) => URL_SAFE_NO_PAD.decode(value)?,
        None if create => {
            let value = bytes::<32>()?;
            store_secret(id, Some(URL_SAFE_NO_PAD.encode(value))).await?;
            value.to_vec()
        }
        None => bail!("Sign in with ChatGPT again"),
    };
    let key = aead::UnboundKey::new(&aead::AES_256_GCM, &material)
        .map_err(|_| anyhow::anyhow!("Invalid ChatGPT session key"))?;
    Ok(aead::LessSafeKey::new(key))
}

fn unseal(key: &aead::LessSafeKey, client: &str, record: &mut [u8]) -> Result<SessionTokens> {
    let (nonce, ciphertext) = record
        .split_at_mut_checked(aead::NONCE_LEN)
        .context("Incomplete ChatGPT session")?;
    let nonce = aead::Nonce::try_assume_unique_for_key(nonce)
        .map_err(|_| anyhow::anyhow!("Invalid session nonce"))?;
    let plaintext = key
        .open_in_place(nonce, aead::Aad::from(client.as_bytes()), ciphertext)
        .map_err(|_| anyhow::anyhow!("Could not unlock the saved ChatGPT session"))?;
    Ok(serde_json::from_slice(plaintext)?)
}

async fn read_tokens(directory: &Path, client: &str) -> Result<SessionTokens> {
    let mut record =
        std::fs::read(token_file(directory, client)?).context("Reading saved ChatGPT session")?;
    unseal(&vault_key(client, false).await?, client, &mut record)
}

fn seal(key: &aead::LessSafeKey, client: &str, tokens: &SessionTokens) -> Result<Vec<u8>> {
    let nonce = aead::Nonce::assume_unique_for_key(bytes()?);
    let mut record = nonce.as_ref().to_vec();
    let mut ciphertext = serde_json::to_vec(tokens)?;
    key.seal_in_place_append_tag(nonce, aead::Aad::from(client.as_bytes()), &mut ciphertext)
        .map_err(|_| anyhow::anyhow!("Could not protect ChatGPT credentials"))?;
    record.extend_from_slice(&ciphertext);
    Ok(record)
}

async fn save_tokens(directory: &Path, client: &str, tokens: &SessionTokens) -> Result<()> {
    let key = vault_key(client, true).await?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(&seal(&key, client, tokens)?)?;
    file.as_file().sync_all()?;
    file.persist(token_file(directory, client)?)?;
    Ok(())
}

pub async fn access(http: &Client, directory: &Path, client: &str) -> Result<String> {
    let current = read_tokens(directory, client).await?;
    if current.expiry > now() + 120 {
        return Ok(current.access_token);
    }
    let session_lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("agent-chatgpt-session.lock"))?;
    let _lock = tokio::task::spawn_blocking(move || -> Result<std::fs::File> {
        session_lock.lock()?;
        Ok(session_lock)
    })
    .await??;
    let current = read_tokens(directory, client).await?;
    if current.expiry > now() + 120 {
        return Ok(current.access_token);
    }
    let updated = grant(
        http,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", client),
            ("refresh_token", &current.refresh_token),
            ("resource", RESOURCE),
        ],
    )
    .await?
    .tokens(Some(current))?;
    save_tokens(directory, client, &updated).await?;
    Ok(updated.access_token)
}

struct Attempt {
    state: String,
    nonce: String,
    verifier: String,
    redirect: String,
}

impl Attempt {
    fn url(&self, client: Option<&str>, host: &str) -> Result<Url> {
        let mut url = Url::parse("https://auth.openai.com/api/accounts/authorize")?;
        let challenge =
            URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, self.verifier.as_bytes()));
        {
            let mut pairs = url.query_pairs_mut();
            pairs.extend_pairs([
                ("client_id", client.unwrap_or(DYNAMIC)),
                ("ext_agent_host_id", host),
                ("response_type", "code"),
                ("redirect_uri", &self.redirect),
                ("scope", SCOPES),
                ("resource", RESOURCE),
                ("state", &self.state),
                ("nonce", &self.nonce),
                ("code_challenge_method", "S256"),
                ("code_challenge", &challenge),
            ]);
            if client.is_none() {
                pairs.append_pair("agent_name_hint", "Batik");
            }
        }
        Ok(url)
    }

    fn callback(&self, target: &str, registered: Option<&str>) -> Result<Option<(String, String)>> {
        let Some(query) = target.strip_prefix("/auth/callback?") else {
            return Ok(None);
        };
        let mut fields = BTreeMap::new();
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            ensure!(
                fields.insert(k, v).is_none(),
                "Invalid repeated sign-in parameter"
            );
        }
        if !fields
            .get("state")
            .is_some_and(|v| v == self.state.as_str())
        {
            return Ok(None);
        }
        ensure!(
            !fields.contains_key("error"),
            "ChatGPT sign-in was declined"
        );
        let issued = fields
            .get("client_id")
            .map(|s| s.as_ref())
            .or(registered)
            .context("Missing ChatGPT registration")?;
        ensure!(
            issued != DYNAMIC
                && !issued.is_empty()
                && issued.len() <= 200
                && issued
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                && registered.is_none_or(|id| id == issued),
            "Unexpected ChatGPT registration"
        );
        let code = fields
            .get("code")
            .filter(|v| !v.is_empty())
            .context("Missing authorization code")?;
        Ok(Some((issued.into(), code.to_string())))
    }

    async fn listen(&self, socket: TcpListener, client: Option<&str>) -> Result<(String, String)> {
        loop {
            let (mut stream, _) = socket.accept().await?;
            let mut line = Vec::new();
            let read = timeout(
                Duration::from_secs(3),
                BufReader::new((&mut stream).take(16 * 1024)).read_until(b'\n', &mut line),
            )
            .await;
            if !matches!(read, Ok(Ok(_))) || !line.ends_with(b"\n") {
                continue;
            }
            let Some(target) = std::str::from_utf8(&line)
                .ok()
                .and_then(|s| s.strip_prefix("GET "))
                .and_then(|s| s.split_once(' '))
                .map(|(target, _)| target)
            else {
                continue;
            };
            let callback = self.callback(target, client);
            let response = if matches!(callback, Ok(Some(_))) {
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nReturn to Batik to finish signing in."
            } else {
                "HTTP/1.1 400 Bad Request\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nSign-in callback was not accepted."
            };
            let _ = stream.write_all(response.as_bytes()).await;
            if let Some(result) = callback? {
                return Ok(result);
            }
        }
    }
}

#[derive(Clone, Deserialize)]
struct Claims {
    sub: String,
    email: Option<String>,
    nonce: String,
}

fn identity(token: &str, keys: &JwkSet, client: &str, nonce: &str) -> Result<Claims> {
    let header = decode_header(token)?;
    let jwk = keys
        .find(&header.kid.context("Missing ID token key ID")?)
        .context("Unknown ID token signing key")?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_issuer(&[ISSUER]);
    validation.set_audience(&[client]);
    validation.set_required_spec_claims(&["exp", "iss", "sub", "aud"]);
    let claims = decode::<Claims>(token, &DecodingKey::from_jwk(jwk)?, &validation)?.claims;
    ensure!(
        !claims.sub.is_empty() && claims.nonce == nonce,
        "ChatGPT identity does not match this sign-in attempt"
    );
    Ok(claims)
}

pub async fn sign_in(
    directory: &Path,
    settings: &Settings,
    client: Option<&str>,
    events: &Sender<Event>,
    cancel: tokio::sync::oneshot::Receiver<()>,
) -> Result<()> {
    if let Some(client) = client {
        ensure!(
            settings.profiles.contains_key(client),
            "Unknown ChatGPT account"
        );
    }
    let host = Settings::host(directory)?;
    let socket = TcpListener::bind(("127.0.0.1", 0))
        .await
        .context("Opening the local ChatGPT sign-in callback")?;
    let attempt = Attempt {
        state: random()?,
        nonce: random()?,
        verifier: random()?,
        redirect: format!(
            "http://127.0.0.1:{}/auth/callback",
            socket.local_addr()?.port()
        ),
    };
    events
        .send(Event::Browser(attempt.url(client, &host)?.to_string()))
        .map_err(|_| anyhow::anyhow!("The sign-in window closed"))?;
    let (issued, code) = tokio::select! {
        result = timeout(Duration::from_secs(300), attempt.listen(socket,client)) => result.context("ChatGPT sign-in timed out")??,
        _ = cancel => bail!("Sign-in cancelled."),
    };
    let _guard = lock(directory, "chatgpt-session")?;
    let http = http()?;
    let response = grant(
        &http,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &issued),
            ("code", &code),
            ("code_verifier", &attempt.verifier),
            ("redirect_uri", &attempt.redirect),
            ("resource", RESOURCE),
        ],
    )
    .await?;
    let keys: JwkSet = http
        .get("https://auth.openai.com/.well-known/jwks.json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let claims = identity(
        response
            .id_token
            .as_deref()
            .context("Missing ChatGPT ID token")?,
        &keys,
        &issued,
        &attempt.nonce,
    )?;
    ensure!(
        Settings::load(directory)?
            .profiles
            .get(&issued)
            .is_none_or(|p| p.subject == claims.sub),
        "Sign in with the originally registered ChatGPT account"
    );
    let tokens = response.tokens(None)?;
    save_tokens(directory, &issued, &tokens).await?;
    Settings::update(directory, |s| {
        s.profiles.insert(
            issued.clone(),
            Profile {
                subject: claims.sub,
                email: claims.email,
                connected: true,
            },
        );
        s.active = Some(issued);
        Ok(())
    })
}

pub async fn sign_out(directory: &Path, settings: &Settings, client: &str) -> Result<String> {
    ensure!(
        settings.profiles.contains_key(client),
        "Unknown ChatGPT account"
    );
    let _guard = lock(directory, "chatgpt-session")?;
    let revoked = async {
        let tokens = read_tokens(directory, client).await?;
        let http = http()?;
        let discovery: serde_json::Value = http
            .get(format!("{ISSUER}/.well-known/openid-configuration"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let endpoint = Url::parse(
            discovery["revocation_endpoint"]
                .as_str()
                .context("Missing revocation endpoint")?,
        )?;
        ensure!(
            endpoint.origin() == Url::parse(ISSUER)?.origin(),
            "Unexpected revocation endpoint"
        );
        let form = [
            ("token", tokens.refresh_token.as_str()),
            ("token_type_hint", "refresh_token"),
            ("client_id", client),
        ];
        for attempt in 0..2 {
            match http.post(endpoint.clone()).form(&form).send().await {
                Ok(response) if response.status().is_success() => return Ok(()),
                Ok(response) if !response.status().is_server_error() => break,
                _ if attempt == 0 => tokio::time::sleep(Duration::from_millis(400)).await,
                _ => break,
            }
        }
        bail!("Revocation unconfirmed")
    }
    .await
    .is_ok();
    store_secret(store_id(client), None).await?;
    let record = token_file(directory, client)?;
    if record.try_exists()? {
        std::fs::remove_file(record)?;
    }
    Settings::update(directory, |s| {
        if let Some(profile) = s.profiles.get_mut(client) {
            profile.connected = false;
        }
        if s.active.as_deref() == Some(client) {
            s.active = None;
        }
        Ok(())
    })?;
    Ok(if revoked { "Signed out of ChatGPT." } else { "Signed out locally. Remote revocation was unconfirmed. Review connected apps in ChatGPT Settings." }.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_registration_binds_callback_state_client_and_pkce_to_the_attempt() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let host = Settings::host(directory.path())?;
        assert_eq!(Settings::host(directory.path())?, host);
        assert!(host.starts_with("urn:uuid:"));
        let attempt = Attempt {
            state: "bound".into(),
            nonce: "nonce".into(),
            verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into(),
            redirect: "http://127.0.0.1:3456/auth/callback".into(),
        };
        let url = attempt.url(None, &host)?;
        let q = url.query_pairs().collect::<BTreeMap<_, _>>();
        assert_eq!(
            q["code_challenge"],
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(q["client_id"], DYNAMIC);
        assert_eq!(q["ext_agent_host_id"], host);
        assert_eq!(q["agent_name_hint"], "Batik");
        assert_eq!(
            attempt.callback("/auth/callback?state=other&code=no", None)?,
            None
        );
        assert!(
            attempt
                .callback(
                    "/auth/callback?state=bound&client_id=dynamic_agent_client&code=a",
                    None
                )
                .is_err()
        );
        assert!(
            attempt
                .callback(
                    "/auth/callback?state=bound&client_id=b&code=a",
                    Some("issued")
                )
                .is_err()
        );
        assert!(
            attempt
                .callback("/auth/callback?state=bound&error=access_denied", None)
                .is_err()
        );
        assert_eq!(
            attempt.callback("/auth/callback?state=bound&code=ok", Some("issued"))?,
            Some(("issued".into(), "ok".into()))
        );
        let returned = attempt.url(Some("issued"), &host)?;
        assert!(!returned.query_pairs().any(|(k, _)| k == "agent_name_hint"));
        Ok(())
    }

    #[test]
    fn signed_identity_requires_its_registered_audience_and_nonce() -> Result<()> {
        // This public test fixture was signed with a disposable RSA key.
        let keys: JwkSet = serde_json::from_value(
            serde_json::json!({"keys":[{"kty":"RSA","kid":"test","alg":"RS256","e":"AQAB","n":"u8wS70MpbNpL85ffCupEBtXUxuoOZRTrb5OM1UWvy6ToI3N9E17NBkLuWwGhWihc9L-scMmcEO-XWl8XFB-4EuApplrMBgK3azXotgiA_hiNw6q84phrHq9X4JolKPYgfpm17d4g0YU01RwgMlsvd-1kcdhC0-0BWWcWB5aBlYUZgCJz7IsTdIPHEls7SLd79kPXbVCDKxtrcb15O-ea_MinJX6kL30hRZfi9tICKVUwXNt0jYXTjoavvifDcj8FxsOxY8xmKjEsJwVaqrlAOZLmKDtATpNZb-W3jxG_K9AW47hqLnmsgPV-Uz6JcWYtBmoyaJs9Vdn5VB_q8W_qtw"}]}),
        )?;
        let token = "eyJhbGciOiJSUzI1NiIsImtpZCI6InRlc3QifQ.eyJpc3MiOiJodHRwczovL2F1dGgub3BlbmFpLmNvbSIsInN1YiI6ImZpeHR1cmUtdXNlciIsImF1ZCI6ImJhdGlrLXRlc3QiLCJub25jZSI6InRlc3Qtbm9uY2UiLCJleHAiOjQxMDI0NDQ4MDB9.t0l40v7loWcFWF4bttFYWaxB-eo5PqChSg81UAE-cJpa2NXAopBJYdou6MM4X_G6xxVxL8NLIt9KsCDd81Y8wqjzJMSZ2pruQ2tem5UhsDQ1LXUBQiWlSd2rQu3GaD9p83-1xrcHUBCvb9K2M9ljcOrjyBpP3UMtiCHgHqvRAPs96JRmKXq4_ZKf4L0aYcf1RCHXU0atNbj5JeHyDTK0WFAk1kg16Gwhc-4whYYcSrFKAiPC3BCGG71l6fr3ruA9kthb_xc9ySz9CMz5QipVGIqymSpcN_2bS5eC2cvz0qwWRXoSy53Yk3OvGeHDt6MVc8PAVwlhbTeSxVfVE-g48Q";
        assert_eq!(
            identity(token, &keys, "batik-test", "test-nonce")?.sub,
            "fixture-user"
        );
        assert!(identity(token, &keys, "other", "test-nonce").is_err());
        assert!(identity(token, &keys, "batik-test", "wrong").is_err());
        let forged = format!("{}.{:A<342}", token.rsplit_once('.').unwrap().0, "");
        assert!(identity(&forged, &keys, "batik-test", "test-nonce").is_err());
        Ok(())
    }

    #[test]
    fn sealed_credentials_are_bound_to_their_registration() -> Result<()> {
        let key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, &bytes::<32>()?).unwrap(),
        );
        let tokens = SessionTokens {
            access_token: "access-fixture".into(),
            refresh_token: "refresh-fixture".into(),
            scope: SCOPES.into(),
            expiry: 123,
        };
        let mut record = seal(&key, "first", &tokens)?;
        assert!(
            !record
                .windows(tokens.access_token.len())
                .any(|s| s == tokens.access_token.as_bytes())
        );
        assert!(unseal(&key, "other", &mut record.clone()).is_err());
        assert_eq!(
            unseal(&key, "first", &mut record)?.refresh_token,
            tokens.refresh_token
        );
        Ok(())
    }

    #[test]
    fn grant_rotation_preserves_scopes_and_requires_plan_permission() -> Result<()> {
        let response = |scope, refresh| Grant {
            access_token: "fixture".into(),
            refresh_token: refresh,
            scope,
            expires_in: 3600,
            id_token: None,
            token_type: "bearer".into(),
        };
        assert!(
            response(Some("openid".into()), Some("r".into()))
                .tokens(None)
                .is_err()
        );
        let previous = response(Some(SCOPES.into()), Some("r1".into())).tokens(None)?;
        let next = response(None, Some("r2".into())).tokens(Some(previous))?;
        assert_eq!(next.scope, SCOPES);
        assert_eq!(next.refresh_token, "r2");
        Ok(())
    }
}
