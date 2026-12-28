//! Native session boundary. WebView commands never return either bearer token.
use crate::{catalog_sync::address, library_store};
use movex_shared::{AuthRequest, AuthResponse, RefreshRequest, UserDto};
use reqwest::{Client, Response, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tauri::Manager;
use tokio::{sync::Mutex as AsyncMutex, task::spawn_blocking};

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Serialize, Deserialize)]
struct Identity {
    user: UserDto,
    refresh_token: String,
}

struct Login {
    identity: Identity,
    access: String,
}

struct Account {
    server: String,
    key: String,
    root: PathBuf,
    client: Client,
    login: Mutex<Option<Login>>,
    network: AsyncMutex<()>,
    local: Mutex<()>,
}

#[cfg(all(not(test), any(target_os = "macos", target_os = "windows")))]
mod vault {
    use super::*;
    fn entry(key: &str) -> Result<keyring::Entry> {
        keyring::Entry::new("app.movex.desktop", key).map_err(|_| "vault".into())
    }
    pub fn load(key: &str) -> Result<Option<Identity>> {
        match entry(key)?.get_password() {
            Ok(value) => serde_json::from_str(&value)
                .map(Some)
                .map_err(|_| "vault".into()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("vault".into()),
        }
    }
    pub fn save(key: &str, value: Option<&Identity>) -> Result<()> {
        match value {
            Some(identity) => entry(key)?
                .set_password(&serde_json::to_string(identity).map_err(|_| "vault")?)
                .map_err(|_| "vault".into()),
            None => match entry(key)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(_) => Err("vault".into()),
            },
        }
    }
}

#[cfg(all(not(test), not(any(target_os = "macos", target_os = "windows"))))]
mod vault {
    use super::*;
    pub fn load(_: &str) -> Result<Option<Identity>> {
        Ok(None)
    }
    pub fn save(_: &str, _: Option<&Identity>) -> Result<()> {
        Err("vault".into())
    }
}

#[cfg(test)]
mod vault {
    use super::*;
    static ITEMS: OnceLock<Mutex<HashMap<String, Identity>>> = OnceLock::new();
    pub fn load(key: &str) -> Result<Option<Identity>> {
        Ok(ITEMS
            .get_or_init(Default::default)
            .lock()
            .unwrap()
            .get(key)
            .cloned())
    }
    pub fn save(key: &str, value: Option<&Identity>) -> Result<()> {
        let mut items = ITEMS.get_or_init(Default::default).lock().unwrap();
        if let Some(value) = value {
            items.insert(key.to_owned(), value.clone());
        } else {
            items.remove(key);
        }
        Ok(())
    }
}

fn trusted_server(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https" || matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
    })
}

fn checked(response: reqwest::Result<Response>) -> Result<Response> {
    let response = response.map_err(|_| "network")?;
    match response.status().as_u16() {
        200..=299 => Ok(response),
        401 | 403 => Err("unauthorized".into()),
        409 => Err("taken".into()),
        400 | 422 => Err("invalid".into()),
        _ => Err("unavailable".into()),
    }
}

impl Account {
    fn open(root: &Path, server: String) -> Result<Self> {
        let mut hasher = Sha256::new();
        hasher.update(root.as_os_str().as_encoded_bytes());
        hasher.update([0]);
        hasher.update(server.as_bytes());
        let key = format!("{:x}", hasher.finalize());
        let root = root.join(&key);
        std::fs::create_dir_all(root.join("guest")).map_err(|_| "storage")?;
        let login = if root.join("active").is_file() {
            vault::load(&key)?.map(|identity| Login {
                identity,
                access: String::new(),
            })
        } else {
            None
        };
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|_| "network")?;
        Ok(Self {
            server,
            key,
            root,
            client,
            login: Mutex::new(login),
            network: AsyncMutex::new(()),
            local: Mutex::new(()),
        })
    }

    fn user(&self) -> Option<UserDto> {
        self.login
            .lock()
            .unwrap()
            .as_ref()
            .map(|l| l.identity.user.clone())
    }

    fn dir(&self) -> PathBuf {
        self.root.join(
            self.user()
                .map(|u| u.id.to_string())
                .unwrap_or_else(|| "guest".into()),
        )
    }

    fn check(&self, expected: &str) -> Result<()> {
        if self
            .user()
            .map(|u| u.id.to_string())
            .as_deref()
            .unwrap_or("guest")
            == expected
        {
            Ok(())
        } else {
            Err("unauthorized".into())
        }
    }

    fn snapshot(&self) -> Result<Value> {
        let _lock = self.local.lock().unwrap();
        let dir = self.dir();
        let user = self.user();
        let mut state = library_store::snapshot(&dir)?;
        let offer = user.is_some()
            && !dir.join("merge-decided").exists()
            && library_store::snapshot(&self.root.join("guest"))?["records"]
                .as_array()
                .is_some_and(|r| !r.is_empty());
        state["user"] = json!(user);
        state["merge_available"] = json!(offer);
        if user.is_none() {
            state["pending"] = json!(0);
        }
        Ok(state)
    }

    fn install(&self, auth: AuthResponse) -> Result<()> {
        let _lock = self.local.lock().unwrap();
        let identity = Identity {
            user: auth.user,
            refresh_token: auth.refresh_token,
        };
        std::fs::create_dir_all(self.root.join(identity.user.id.to_string()))
            .map_err(|_| "storage")?;
        vault::save(&self.key, Some(&identity))?;
        std::fs::write(self.root.join("active"), []).map_err(|_| "storage")?;
        *self.login.lock().unwrap() = Some(Login {
            identity,
            access: auth.access_token,
        });
        Ok(())
    }

    async fn auth(&self, expected: &str, mode: &str, request: AuthRequest) -> Result<()> {
        if !matches!(mode, "login" | "register") || !trusted_server(&self.server) {
            return Err("invalid".into());
        }
        let _guard = self.network.lock().await;
        self.check(expected)?;
        let current = self.user();
        if current
            .as_ref()
            .is_some_and(|user| mode != "login" || user.username != request.username.trim())
        {
            return Err("unauthorized".into());
        }
        let res = checked(
            self.client
                .post(format!("{}/api/auth/{mode}", self.server))
                .json(&request)
                .send()
                .await,
        )?;
        let auth: AuthResponse = res.json().await.map_err(|_| "invalid")?;
        if current.is_some_and(|user| user.id != auth.user.id) {
            return Err("unauthorized".into());
        }
        self.install(auth)
    }

    async fn access(&self, force: bool) -> Result<String> {
        if !trusted_server(&self.server) {
            return Err("invalid".into());
        }
        let identity = {
            let lock = self.login.lock().unwrap();
            let login = lock.as_ref().ok_or("unauthorized")?;
            if !force && !login.access.is_empty() {
                return Ok(login.access.clone());
            }
            login.identity.clone()
        };
        let res = checked(
            self.client
                .post(format!("{}/api/auth/refresh", self.server))
                .json(&RefreshRequest {
                    refresh_token: identity.refresh_token,
                })
                .send()
                .await,
        )?;
        let auth: AuthResponse = res.json().await.map_err(|_| "invalid")?;
        if auth.user.id != identity.user.id {
            return Err("unauthorized".into());
        }
        let token = auth.access_token.clone();
        self.install(auth)?;
        Ok(token)
    }

    async fn logout(&self, expected: &str) -> Result<()> {
        let _guard = self.network.lock().await;
        self.check(expected)?;
        let remote = async {
            for retry in [false, true] {
                let access = self.access(retry).await?;
                let result = checked(
                    self.client
                        .post(format!("{}/api/auth/logout", self.server))
                        .bearer_auth(access)
                        .send()
                        .await,
                );
                if !matches!(&result,Err(error) if error=="unauthorized" && !retry) {
                    return result.map(|_| ());
                }
            }
            Err("unauthorized".into())
        }
        .await;
        let _lock = self.local.lock().unwrap();
        if self.root.join("active").exists() {
            std::fs::remove_file(self.root.join("active")).map_err(|_| "storage")?;
        }
        *self.login.lock().unwrap() = None;
        vault::save(&self.key, None)?;
        remote.map_err(|_| "logout_offline".into())
    }

    async fn sync(&self, expected: &str) -> Result<()> {
        let _guard = self.network.lock().await;
        self.check(expected)?;
        if self.user().is_none() {
            return Ok(());
        }
        for retry in [false, true] {
            let access = self.access(retry).await?;
            match library_store::sync(&self.dir(), &self.client, &self.server, &access).await {
                Err(e) if e == "unauthorized" && !retry => continue,
                other => return other.map(|_| ()),
            }
        }
        Err("unauthorized".into())
    }
}

async fn account(app: tauri::AppHandle, raw: String) -> Result<Arc<Account>> {
    static ACCOUNTS: OnceLock<Mutex<HashMap<String, Arc<Account>>>> = OnceLock::new();
    let server = address(&raw)?;
    let root = app
        .path()
        .app_data_dir()
        .map_err(|_| "storage")?
        .join("profiles");
    spawn_blocking(move || {
        let mut map = ACCOUNTS.get_or_init(Default::default).lock().unwrap();
        if let Some(a) = map.get(&server) {
            return Ok(a.clone());
        }
        let a = Arc::new(Account::open(&root, server.clone())?);
        map.insert(server, a.clone());
        Ok(a)
    })
    .await
    .map_err(|_| "storage")?
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    View,
    Migrate {
        records: Vec<Value>,
    },
    Auth {
        mode: String,
        username: String,
        password: String,
    },
    Sync,
    Logout,
    Change {
        id: String,
        patch: Value,
    },
    Merge {
        accept: bool,
    },
    Resolve {
        id: String,
        field: String,
        use_local: bool,
    },
    Rekey {
        aliases: Vec<(String, String)>,
    },
}

impl Account {
    fn local_action(&self, expected: &str, action: Action) -> Result<()> {
        let _lock = self.local.lock().unwrap();
        self.check(expected)?;
        let dir = self.dir();
        match action {
            Action::Migrate { records } => {
                library_store::import_guest(&self.root.join("guest"), records)?;
            }
            Action::Change { id, patch } => {
                library_store::change(&dir, &id, patch)?;
            }
            Action::Resolve {
                id,
                field,
                use_local,
            } => {
                library_store::resolve(&dir, &id, &field, use_local)?;
            }
            Action::Merge { accept } if self.user().is_some() => {
                if accept {
                    library_store::merge_guest(&dir, &self.root.join("guest"))?;
                }
                std::fs::write(dir.join("merge-decided"), []).map_err(|_| "storage")?;
            }
            Action::Rekey { aliases } => library_store::rekey(&dir, &aliases)?,
            _ => return Err("invalid".into()),
        }
        Ok(())
    }

    async fn execute(self: &Arc<Self>, expected: String, action: Action) -> Result<Value> {
        let result = match action {
            Action::View => Ok(()),
            Action::Auth {
                mode,
                username,
                password,
            } => self
                .auth(&expected, &mode, AuthRequest { username, password })
                .await
                .map_err(|e| {
                    if e == "unauthorized" && expected == "guest" {
                        "credentials".into()
                    } else {
                        e
                    }
                }),
            Action::Sync => self.sync(&expected).await,
            Action::Logout => self.logout(&expected).await,
            other => {
                let session = self.clone();
                spawn_blocking(move || session.local_action(&expected, other))
                    .await
                    .map_err(|_| "storage")?
            }
        };
        let session = self.clone();
        let mut data = spawn_blocking(move || session.snapshot())
            .await
            .map_err(|_| "storage")??;
        if let Err(e) = result {
            data["error"] = json!(match e.as_str() {
                "unauthorized" | "invalid" | "taken" | "credentials" | "vault" | "storage"
                | "logout_offline" | "network" => e,
                "library network error" => "network".into(),
                _ => "unavailable".into(),
            });
        }
        Ok(data)
    }
}

#[tauri::command]
pub async fn profile(
    app: tauri::AppHandle,
    server_url: String,
    expected: String,
    action: Action,
) -> Result<Value> {
    account(app, server_url)
        .await?
        .execute(expected, action)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn credentials_only_over_tls_or_loopback() {
        for raw in [
            "https://example.test",
            "http://localhost:8080",
            "http://[::1]:8080",
        ] {
            assert!(trusted_server(&address(raw).unwrap()));
        }
        assert!(!trusted_server("http://localhost.example.test"));
        assert!(address("http://test@localhost:8080").is_err());
    }

    #[tokio::test]
    async fn guest_migration_is_once_and_scoped() {
        let tmp = tempdir().unwrap();
        let a = Account::open(tmp.path(), "http://localhost:8080".into()).unwrap();
        let migrate = || Action::Migrate {
            records: vec![json!({"title_id":"a","favorite":true})],
        };
        assert!(a
            .local_action(
                "guest",
                Action::Migrate {
                    records: vec![
                        json!({"title_id":"partial","favorite":true}),
                        json!({"title_id":""})
                    ]
                }
            )
            .is_err());
        assert_eq!(a.snapshot().unwrap()["records"], json!([]));
        a.local_action("guest", migrate()).unwrap();
        assert_eq!(a.snapshot().unwrap()["records"][0]["favorite"], true);
        a.local_action(
            "guest",
            Action::Change {
                id: "a".into(),
                patch: Value::Null,
            },
        )
        .unwrap();
        a.local_action("guest", migrate()).unwrap();
        assert_eq!(a.snapshot().unwrap()["records"], json!([]));
        assert!(a.local_action("unrelated", migrate()).is_err());
        let b = Account::open(tmp.path(), "http://localhost:8081".into()).unwrap();
        assert_ne!(a.dir(), b.dir());
    }

    #[tokio::test]
    #[ignore = "registers temporary users on MOVEX_TEST_PROFILE"]
    async fn live_profile() {
        let url = address(&std::env::var("MOVEX_TEST_PROFILE").unwrap()).unwrap();
        let first = tempdir().unwrap();
        let second = tempdir().unwrap();
        let open = |path: &Path| Arc::new(Account::open(path, url.clone()).unwrap());
        let a = open(first.path());
        let b = open(second.path());
        let name = format!("test_{}", rand::random::<u64>());
        let password = format!("test_{}", rand::random::<u64>());
        let auth = |mode: &str, username: &str| Action::Auth {
            mode: mode.into(),
            username: username.into(),
            password: password.clone(),
        };
        let edit = |patch| Action::Change {
            id: "mx:1".into(),
            patch,
        };
        a.local_action("guest", edit(json!({"favorite":true})))
            .unwrap();
        let view = a
            .execute("guest".into(), auth("register", &name))
            .await
            .unwrap();
        assert_eq!(view["merge_available"], true, "{view}");
        let id = a.user().unwrap().id.to_string();
        a.local_action(&id, Action::Merge { accept: true }).unwrap();
        a.sync(&id).await.unwrap();
        let duplicate = b
            .execute("guest".into(), auth("register", &name))
            .await
            .unwrap();
        assert_eq!(duplicate["error"], "taken");
        b.execute("guest".into(), auth("login", &name))
            .await
            .unwrap();
        b.sync(&id).await.unwrap();
        assert_eq!(b.snapshot().unwrap()["records"][0]["favorite"], true);
        b.local_action(&id, edit(json!({"status":"planned"})))
            .unwrap();
        a.local_action(
            &id,
            edit(json!({"status":"watching","progress":{"position_sec":99}})),
        )
        .unwrap();
        a.sync(&id).await.unwrap();
        b.sync(&id).await.unwrap();
        let v = b.snapshot().unwrap();
        assert_eq!(v["records"][0]["progress"]["position_sec"], 99);
        assert_eq!(v["conflicts"][0]["field"], "status");
        b.local_action(
            &id,
            Action::Resolve {
                id: "mx:1".into(),
                field: "status".into(),
                use_local: true,
            },
        )
        .unwrap();
        b.local_action(&id, edit(json!({"progress":{"position_sec":12}})))
            .unwrap();
        b.sync(&id).await.unwrap();
        drop(a);
        let a = open(first.path());
        a.sync(&id).await.unwrap();
        let record = a.snapshot().unwrap()["records"][0].clone();
        assert_eq!(record["status"], "planned");
        assert_eq!(record["progress"]["position_sec"], 12);
        let token = a.access(false).await.unwrap();
        a.logout(&id).await.unwrap();
        assert!(a.user().is_none());
        assert_eq!(
            a.client
                .get(format!("{url}/api/auth/me"))
                .bearer_auth(token)
                .send()
                .await
                .unwrap()
                .status(),
            401
        );
        let other = a
            .execute("guest".into(), auth("register", &format!("{name}b")))
            .await
            .unwrap();
        assert!(other["user"].is_object());
        assert_eq!(other["records"], json!([]));
        assert!(a
            .local_action(&id, edit(json!({"favorite":false})))
            .is_err());
        a.logout(&a.user().unwrap().id.to_string()).await.unwrap();
        b.logout(&id).await.unwrap();
    }
}
