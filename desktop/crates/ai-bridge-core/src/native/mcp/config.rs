//! Global inert configuration and a separate exact launch-authority record.
use super::{hash, lock};
use crate::{
    cli::Env,
    search::fs::{real_path, stamp},
    Paths,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const MAX_SERVERS: usize = 32;
/// What a launch grant's signature covers, so it can never pass for another kind of grant.
const GRANT_PURPOSE: &str = "native-mcp";
/// What Settings says of a server whose grant is an older release's: the plain digest it wrote.
pub const OLDER_GRANT: &str = "This server was enabled by an older version of AI Bridge, and this version cannot confirm that, so it does not start until you enable it again.";
fn directory_identity(path: &Path) -> Result<String, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x02000000);
    }
    let file = options
        .open(path)
        .map_err(|_| "Cannot identify MCP fixed cwd")?;
    Ok(crate::search::fs::stamp_file(&file)
        .map_err(|_| "Cannot identify MCP fixed cwd")?
        .identity)
}
fn binary_identity(path: &Path) -> Result<Value, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    use std::sync::OnceLock;
    type BinaryCache = Mutex<BTreeMap<PathBuf, (String, String)>>;
    static CACHE: OnceLock<BinaryCache> = OnceLock::new();
    let before = stamp(path).map_err(|_| "Cannot identify MCP executable")?;
    let mut cache = lock(CACHE.get_or_init(|| Mutex::new(BTreeMap::new())));
    if let Some((signature, sha)) = cache.get(path).filter(|(s, _)| s == &before.signature) {
        return Ok(json!({"signature":signature,"sha256":sha}));
    }
    if before.size > 256 * 1024 * 1024 {
        return Err("Native MCP executable exceeds 256 MiB inspection limit".into());
    }
    let mut f = std::fs::File::open(path).map_err(|_| "Cannot inspect MCP executable")?;
    let mut h = Sha256::new();
    let mut b = [0u8; 64 * 1024];
    let mut total = 0;
    loop {
        let n = f
            .read(&mut b)
            .map_err(|_| "Cannot inspect MCP executable")?;
        if n == 0 {
            break;
        }
        total += n;
        if total > 256 * 1024 * 1024 {
            return Err("Native MCP executable inspection limit exceeded".into());
        }
        h.update(&b[..n]);
    }
    if stamp(path).map_err(|_| "MCP executable disappeared")? != before {
        return Err("MCP executable changed while inspected".into());
    }
    let sha = format!("{:x}", h.finalize());
    if cache.len() >= 128 {
        cache.clear();
    }
    cache.insert(path.into(), (before.signature.clone(), sha.clone()));
    Ok(json!({"signature":before.signature,"sha256":sha}))
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "lowercase", deny_unknown_fields)]
pub enum Binding {
    Literal {
        value: String,
    },
    Environment {
        #[serde(rename = "environmentVariable")]
        environment_variable: String,
    },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Header {
    pub environment_variable: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Config {
    Stdio {
        command: String,
        args: Vec<String>,
        cwd: String,
        env: BTreeMap<String, Binding>,
    },
    Http {
        url: String,
        headers: BTreeMap<String, Header>,
    },
    Sse {
        url: String,
        headers: BTreeMap<String, Header>,
    },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub revision: String,
    pub enabled_revision: Option<String>,
    pub config: Config,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    servers: Vec<Server>,
}
pub struct ConfigStore {
    pub path: PathBuf,
    grants: PathBuf,
    gate: Mutex<()>,
}

fn variable(n: &str) -> bool {
    !n.is_empty() && n.len() <= 256 && n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
pub fn url(raw: &str) -> Result<url::Url, String> {
    let u = url::Url::parse(raw).map_err(|_| "Invalid MCP endpoint URL")?;
    let local = u.host_str().is_some_and(|h| {
        h == "localhost"
            || h.trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|a| a.is_loopback())
    });
    if !(u.scheme() == "https" || u.scheme() == "http" && local)
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err("Use HTTPS or loopback HTTP without credentials, query or fragment.".into());
    }
    Ok(u)
}
fn env_value(n: &str) -> Result<String, String> {
    if !variable(n) {
        return Err("Invalid environment variable name".into());
    }
    std::env::var(n)
        .ok()
        .filter(|s| !s.is_empty() && !s.contains('\0'))
        .ok_or_else(|| format!("Referenced environment variable {n} is missing or invalid"))
}
impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if serde_json::to_vec(self)
            .map_err(|_| "Invalid config")?
            .len()
            > 128 * 1024
        {
            return Err("MCP configuration is too large".into());
        }
        match self {
            Self::Stdio {
                command,
                args,
                cwd,
                env,
            } => {
                if !Path::new(command).is_absolute()
                    || !Path::new(cwd).is_absolute()
                    || command.contains('\0')
                    || cwd.contains('\0')
                    || args.len() > 128
                    || args.iter().any(|s| s.contains('\0') || s.len() > 16384)
                {
                    return Err("Stdio requires an absolute executable, fixed absolute cwd and valid arguments".into());
                }
                for (k, v) in env {
                    if !variable(k) {
                        return Err("Invalid environment variable name".into());
                    }
                    match v {
                        Binding::Literal { value } if value.contains('\0') => {
                            return Err("Invalid environment binding".into())
                        }
                        Binding::Environment {
                            environment_variable,
                        } if !variable(environment_variable) => {
                            return Err("Invalid environment reference".into())
                        }
                        _ => {}
                    }
                }
            }
            Self::Http { url: raw, headers } | Self::Sse { url: raw, headers } => {
                url(raw)?;
                for (name, header) in headers {
                    reqwest::header::HeaderName::from_bytes(name.as_bytes())
                        .map_err(|_| "Invalid header name")?;
                    if [
                        "host",
                        "content-length",
                        "connection",
                        "transfer-encoding",
                        "content-type",
                        "accept",
                        "mcp-session-id",
                        "mcp-protocol-version",
                    ]
                    .contains(&name.to_ascii_lowercase().as_str())
                    {
                        return Err("Protocol-owned header is reserved".into());
                    }
                    if !variable(&header.environment_variable)
                        || header
                            .prefix
                            .as_ref()
                            .is_some_and(|s| s.contains(['\r', '\n', '\0']) || s.len() > 256)
                    {
                        return Err("Invalid header environment reference or prefix".into());
                    }
                }
            }
        }
        Ok(())
    }
    /// Launch identity is public and binds executable content/identity and directory identity.
    pub fn identity(&self) -> Result<Value, String> {
        self.validate()?;
        match self {
            Self::Stdio { command, cwd, .. } => {
                let executable =
                    real_path(Path::new(command)).map_err(|_| "MCP executable unavailable")?;
                let directory =
                    real_path(Path::new(cwd)).map_err(|_| "MCP fixed cwd unavailable")?;
                if !executable.is_file() || !directory.is_dir() {
                    return Err("MCP executable/cwd has wrong type".into());
                }
                Ok(
                    json!({"executable":executable,"binary":binary_identity(&executable)?,"cwd":directory,"cwdIdentity":directory_identity(&directory)?}),
                )
            }
            _ => Ok(json!({})),
        }
    }
    pub fn resolve(&self, roots: &[PathBuf]) -> Result<Resolved, String> {
        self.validate()?;
        match self {
            Self::Stdio {
                command,
                args,
                cwd: _,
                env,
            } => {
                let identity = self.identity()?;
                let executable = PathBuf::from(
                    identity["executable"]
                        .as_str()
                        .ok_or("Invalid launch identity")?,
                );
                let directory =
                    PathBuf::from(identity["cwd"].as_str().ok_or("Invalid cwd identity")?);
                if roots
                    .iter()
                    .any(|r| executable.starts_with(r) || directory.starts_with(r))
                {
                    return Err("Native MCP requires a globally installed executable and fixed cwd outside the current workspace roots".into());
                }
                let mut resolved = Env::new();
                // Only OS bootstrapping variables, never ambient provider/Claude credentials.
                for key in [
                    "SystemRoot",
                    "WINDIR",
                    "ComSpec",
                    "TEMP",
                    "TMP",
                    "HOME",
                    "USERPROFILE",
                    "PATH",
                    "PATHEXT",
                ] {
                    if let Ok(v) = std::env::var(key) {
                        resolved.set(key, v);
                    }
                }
                for (key, b) in env {
                    resolved.set(
                        key,
                        match b {
                            Binding::Literal { value } => value.clone(),
                            Binding::Environment {
                                environment_variable,
                            } => env_value(environment_variable)?,
                        },
                    );
                }
                let _ = command;
                Ok(Resolved::Stdio {
                    command: executable.to_string_lossy().into(),
                    args: args.clone(),
                    cwd: directory,
                    env: resolved,
                })
            }
            Self::Http { url: raw, headers } | Self::Sse { url: raw, headers } => {
                let mut resolved = vec![];
                for (key, b) in headers {
                    let value = format!(
                        "{}{}",
                        b.prefix.as_deref().unwrap_or(""),
                        env_value(&b.environment_variable)?
                    );
                    reqwest::header::HeaderValue::from_str(&value)
                        .map_err(|_| "Invalid resolved MCP header value")?;
                    resolved.push((key.clone(), value));
                }
                Ok(Resolved::Http {
                    url: url(raw)?,
                    headers: resolved,
                    sse: matches!(self, Self::Sse { .. }),
                })
            }
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub enum Resolved {
    Stdio {
        command: String,
        args: Vec<String>,
        cwd: PathBuf,
        env: Env,
    },
    Http {
        url: url::Url,
        headers: Vec<(String, String)>,
        sse: bool,
    },
}
impl ConfigStore {
    pub fn new(paths: &Paths) -> Self {
        Self {
            path: paths.data_dir().join("native-mcp.json"),
            grants: paths.data_dir().join("native-mcp-grants.json"),
            gate: Mutex::new(()),
        }
    }
    fn read(&self) -> Result<Document, String> {
        let d: Document = read(&self.path)?
            .map(|v| {
                serde_json::from_value(v)
                    .map_err(|_| "Native MCP config is unreadable; preserved".to_owned())
            })
            .transpose()?
            .unwrap_or(Document {
                version: 1,
                servers: vec![],
            });
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        if d.version != 1 || d.servers.len() > MAX_SERVERS {
            return Err("Unsupported native MCP configuration version or server limit".into());
        }
        for s in &d.servers {
            // The app's own computer use server is never stored: one in the file under its id would
            // be taken for it, start with no grant and get the whole environment.
            if s.id == super::computer_use::SERVER_ID {
                return Err(
                    "A stored MCP server uses the id of the app's own computer use server; the file was preserved and no stored server starts".into(),
                );
            }
            if uuid::Uuid::parse_str(&s.id).is_err()
                || uuid::Uuid::parse_str(&s.revision).is_err()
                || s.name.trim().is_empty()
                || s.name.len() > 256
                || !ids.insert(&s.id)
                || !names.insert(&s.name)
            {
                return Err("Invalid or duplicate native MCP server identity".into());
            }
            s.config.validate()?;
        }
        Ok(d)
    }
    fn grants(&self) -> Result<Value, String> {
        match read(&self.grants)? {
            None => Ok(json!({})),
            Some(v)
                if v.as_object().is_some_and(|g| {
                    g.iter().all(|(k, v)| {
                        uuid::Uuid::parse_str(k).is_ok()
                            && v.as_str().is_some_and(|s| {
                                s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
                            })
                    })
                }) =>
            {
                Ok(v)
            }
            _ => Err("Native MCP grant store is unreadable; preserved".into()),
        }
    }
    pub(super) fn authority(s: &Server) -> Result<String, String> {
        Ok(hash(
            &json!({"id":s.id,"revision":s.revision,"name":s.name,"config":s.config,"identity":s.config.identity()?}),
        ))
    }
    fn data_dir(&self) -> &Path {
        self.grants.parent().unwrap_or(Path::new("."))
    }
    /// A grant is this install's signature of the server's id and authority (`native/grant_key.rs`),
    /// so a grant file written by anything but Settings, an older release's included, starts nothing.
    fn seal(&self, s: &Server) -> Result<String, String> {
        super::super::grant_key::sign(
            self.data_dir(),
            GRANT_PURPOSE,
            &format!("{}\n{}", s.id, Self::authority(s)?),
        )
    }
    fn enabled(&self, s: &Server, g: &Value) -> bool {
        s.enabled_revision.as_deref() == Some(&s.revision)
            && Self::authority(s).is_ok_and(|h| {
                super::super::grant_key::verify(
                    self.data_dir(),
                    GRANT_PURPOSE,
                    &format!("{}\n{h}", s.id),
                    g[&s.id].as_str(),
                )
            })
    }
    /// The servers an older release enabled: their grant is the unsigned digest it wrote, so they
    /// are off until the user enables them again, and Settings says why rather than only "disabled".
    pub fn enabled_by_an_older_release(&self) -> Result<std::collections::HashSet<String>, String> {
        let _g = lock(&self.gate);
        let d = self.read()?;
        let g = self.grants()?;
        Ok(d.servers
            .iter()
            .filter(|s| {
                s.enabled_revision.as_deref() == Some(&s.revision)
                    && Self::authority(s).is_ok_and(|h| g[&s.id].as_str() == Some(h.as_str()))
            })
            .map(|s| s.id.clone())
            .collect())
    }
    pub fn list(&self) -> Result<Vec<(Server, bool)>, String> {
        let _g = lock(&self.gate);
        let d = self.read()?;
        let g = self.grants()?;
        Ok(d.servers
            .into_iter()
            .map(|s| {
                let on = self.enabled(&s, &g);
                (s, on)
            })
            .collect())
    }
    pub fn generation(&self) -> Result<String, String> {
        let _g = lock(&self.gate);
        Ok(hash(
            &json!({"config":self.read()?,"grants":self.grants()?}),
        ))
    }
    pub fn check(&self, s: &Server, resolved: &Resolved, roots: &[PathBuf]) -> Result<(), String> {
        let _g = lock(&self.gate);
        let d = self.read()?;
        let g = self.grants()?;
        let current = d
            .servers
            .iter()
            .find(|v| v.id == s.id)
            .ok_or("MCP server was deleted")?;
        if serde_json::to_value(current).ok() != serde_json::to_value(s).ok()
            || !self.enabled(current, &g)
            || &current.config.resolve(roots)? != resolved
        {
            return Err(
                "MCP configuration, environment or launch authorization changed; approval is stale"
                    .into(),
            );
        }
        Ok(())
    }
    pub fn mutate(&self, action: &str, p: &Value) -> Result<Value, String> {
        let _g = lock(&self.gate);
        let mut d = self.read()?;
        let mut grants = self.grants()?;
        if action == "create" {
            if d.servers.len() >= MAX_SERVERS {
                return Err("Native MCP server limit reached".into());
            }
            let s = parse_server(p)?;
            if d.servers.iter().any(|v| v.name == s.name) {
                return Err("MCP server names must be unique".into());
            }
            d.servers.push(s.clone());
            atomic(&self.path, &json!(d))?;
            return Ok(json!({"server":public(&s,false)}));
        }
        let id = p["serverId"].as_str().ok_or("serverId is required")?;
        let i = d
            .servers
            .iter()
            .position(|s| s.id == id)
            .ok_or("Unknown native MCP server")?;
        if p["revision"] != d.servers[i].revision {
            return Err("Native MCP revision is stale; refresh settings".into());
        }
        let update = if action == "update" {
            let mut s = parse_server(p)?;
            s.id = id.into();
            if d.servers.iter().any(|v| v.id != id && v.name == s.name) {
                return Err("MCP server names must be unique".into());
            }
            Some(s)
        } else {
            None
        };
        let enabled = if action == "enable" {
            let enabled = p["enabled"].as_bool().ok_or("enabled is required")?;
            if enabled {
                d.servers[i].config.resolve(&[])?;
                Self::authority(&d.servers[i])?;
            }
            enabled
        } else {
            false
        };
        if !matches!(action, "update" | "delete" | "enable") {
            return Err("Unknown native MCP mutation".into());
        }
        grants.as_object_mut().unwrap().remove(id);
        // Revoke first. A failed config save may disable an old record, never authorize a new one.
        atomic(&self.grants, &grants)?;
        match action {
            "delete" => {
                d.servers.remove(i);
                atomic(&self.path, &json!(d))?;
                Ok(json!({"serverId":id}))
            }
            "update" => {
                let s = update.unwrap();
                d.servers[i] = s.clone();
                atomic(&self.path, &json!(d))?;
                Ok(json!({"server":public(&s,false)}))
            }
            "enable" => {
                let on = enabled;
                if on {
                    let s = &d.servers[i];
                    s.config.resolve(&[])?;
                    grants[id] = json!(self.seal(s)?);
                    d.servers[i].enabled_revision = Some(s.revision.clone());
                } else {
                    d.servers[i].enabled_revision = None;
                }
                atomic(&self.path, &json!(d))?;
                atomic(&self.grants, &grants)?;
                Ok(json!({"server":public(&d.servers[i],on)}))
            }
            _ => Err("Unknown native MCP mutation".into()),
        }
    }
}
fn parse_server(p: &Value) -> Result<Server, String> {
    let name = p["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 256)
        .ok_or("Enter a unique server name")?;
    let config: Config = serde_json::from_value(p["config"].clone())
        .map_err(|_| "Invalid native MCP configuration")?;
    config.validate()?;
    Ok(Server {
        id: uuid::Uuid::new_v4().to_string(),
        revision: uuid::Uuid::new_v4().to_string(),
        name: name.into(),
        enabled_revision: None,
        config,
    })
}
pub fn public(s: &Server, enabled: bool) -> Value {
    json!({"id":s.id,"name":s.name,"revision":s.revision,"enabled":enabled,"config":s.config,"status":if enabled{"idle"}else{"disabled"}})
}
fn read(p: &Path) -> Result<Option<Value>, String> {
    match std::fs::read(p) {
        Ok(b) if b.len() <= 4 * 1024 * 1024 => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|_| "Native MCP file is unreadable; preserved".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err("Could not read native MCP file; preserved".into()),
    }
}
fn atomic(p: &Path, v: &Value) -> Result<(), String> {
    use std::io::Write;
    std::fs::create_dir_all(p.parent().unwrap())
        .map_err(|_| "Could not create native MCP config directory")?;
    let t = p.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> std::io::Result<()> {
        let mut o = std::fs::OpenOptions::new();
        o.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&t)?;
        f.write_all(v.to_string().as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&t, p)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(t);
        return Err("Could not atomically save native MCP configuration".into());
    }
    Ok(())
}
