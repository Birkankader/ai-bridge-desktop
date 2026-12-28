//! The organization's settings: what an app needs to start in this office without anybody typing it
//! (the model gateway and its models, the Jira, Bitbucket and Confluence servers, where bug reports
//! go, the organization's own agents). The office's admin uploads them once on the admin page, from
//! the very files an organization build is made with (`desktop/organization/`), and every app of the
//! office takes them from here (`POST /v1/organization`), so nobody copies a file and none of it is in
//! a public release.
//!
//! There is no key, password or token among them, and a file that brings a line this server does not
//! know has that line left out and named.

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::fmt::Write as _;

/// The largest form of the admin page that uploads the files.
pub const MAX_UPLOAD: usize = 512 * 1024;
/// The most agents, and the largest file of one: what the app reads of an agent of its user's.
pub const MAX_AGENTS: usize = 32;
pub const MAX_AGENT_BYTES: usize = 32 * 1024;
/// All agents together.
pub const MAX_AGENTS_BYTES: usize = 256 * 1024;
const MAX_NAME: usize = 64;
const MAX_ADDRESS: usize = 2048;
const MAX_MODEL: usize = 256;
const MAX_ENTRIES: usize = 64;
const MAX_ENTRY: usize = 200;
const MAX_WINDOW: u64 = 100_000_000;
/// What every line of `organization.env` starts with.
const PREFIX: &str = "AI_BRIDGE_ORG_";

/// One of the organization's own agents: a file of `desktop/organization/agents/`, as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub name: String,
    pub text: String,
}

/// The settings as the state file keeps them and as an app is sent them. What is empty is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Organization {
    pub gateway: String,
    pub model: String,
    pub side_model: String,
    /// The context window of `model` in tokens; 0 is none.
    pub model_window: u64,
    pub chat_completions_image_models: Vec<String>,
    pub jira_url: String,
    pub bitbucket_url: String,
    pub confluence_url: String,
    pub bug_report_to: String,
    pub agent_projects: Vec<String>,
    pub agent_markers: Vec<String>,
    pub agents: Vec<Agent>,
}

impl Organization {
    pub fn is_empty(&self) -> bool {
        *self == Organization::default()
    }

    /// What an app compares with the settings it has: the same for the same settings, another for any
    /// change, and empty while there are none.
    pub fn version(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        Sha256::digest(&bytes)
            .iter()
            .take(16)
            .fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            })
    }

    /// The settings without their agents, read from a form or a file by `get`, which gives the text of
    /// a name of [`FIELDS`]. The error names the field and what is wrong with it.
    fn read(get: impl Fn(&str) -> Option<String>) -> Result<Organization, String> {
        let text = |name: &str| get(name).unwrap_or_default().trim().to_owned();
        let address = |name: &str| address(&text(name)).map_err(|why| about(name, &why));
        let model = |name: &str| match text(name) {
            value if value.len() > MAX_MODEL || value.chars().any(char::is_control) => {
                Err(about(name, "model adı çok uzun ya da geçersiz"))
            }
            value => Ok(value),
        };
        let list = |name: &str| list(&text(name)).map_err(|why| about(name, &why));
        let window = match text("MODEL_WINDOW").replace(['.', ' ', '_'], "") {
            empty if empty.is_empty() => 0,
            number => number
                .parse::<u64>()
                .ok()
                .filter(|window| (1..=MAX_WINDOW).contains(window))
                .ok_or_else(|| about("MODEL_WINDOW", "token sayısı bekleniyor"))?,
        };
        Ok(Organization {
            gateway: address("GATEWAY")?,
            model: model("MODEL")?,
            side_model: model("SIDE_MODEL")?,
            model_window: window,
            chat_completions_image_models: list("CHAT_COMPLETIONS_IMAGE_MODELS")?,
            jira_url: address("JIRA_URL")?,
            bitbucket_url: address("BITBUCKET_URL")?,
            confluence_url: address("CONFLUENCE_URL")?,
            bug_report_to: mail(&text("BUG_REPORT_TO"))
                .map_err(|why| about("BUG_REPORT_TO", &why))?,
            agent_projects: list("AGENT_PROJECTS")?,
            agent_markers: list("AGENT_MARKERS")?,
            agents: Vec::new(),
        })
    }

    /// The settings of the admin page's form, whose fields have the names of [`FIELDS`]; the agents
    /// stay as they are.
    pub fn with_form(&self, fields: &[(String, String)]) -> Result<Organization, String> {
        let mut new =
            Organization::read(|name| crate::auth::field(fields, name).map(str::to_owned))?;
        new.agents.clone_from(&self.agents);
        Ok(new)
    }

    /// The settings after the admin uploaded `files`: an `organization.env` gives every value anew, an
    /// agent's `.md` replaces the agent of that name or is added. All of them or none; the second is
    /// the names of the lines and files that were left out.
    pub fn with_files(&self, files: &[Upload]) -> Result<(Organization, Vec<String>), String> {
        let mut new = self.clone();
        let mut left_out = Vec::new();
        let mut used = false;
        for file in files {
            // Some browsers send the path of a file, with either slash.
            let name = file.name.rsplit(['/', '\\']).next().unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let text = std::str::from_utf8(&file.bytes)
                .map_err(|_| format!("{name} UTF-8 bir metin dosyası değil."))?;
            let text = text.trim_start_matches('\u{feff}');
            if name.to_ascii_lowercase().ends_with(".env") {
                let (values, unknown) = read_env(text);
                if values.is_empty() {
                    return Err(format!("{name} içinde {PREFIX}… satırı yok."));
                }
                let agents = std::mem::take(&mut new.agents);
                new = Organization::read(|wanted| {
                    crate::auth::field(&values, wanted).map(str::to_owned)
                })?;
                new.agents = agents;
                left_out.extend(unknown);
                used = true;
            } else if let Some(agent) = name.strip_suffix(".md") {
                let agent = agent_of(agent, text)?;
                match new.agents.iter_mut().find(|kept| kept.name == agent.name) {
                    Some(kept) => *kept = agent,
                    None => new.agents.push(agent),
                }
                used = true;
            } else {
                left_out.push(name.to_owned());
            }
        }
        if !used {
            return Err("organization.env ya da agents klasöründen bir .md dosyası seçin.".into());
        }
        new.agents.sort_by(|a, b| a.name.cmp(&b.name));
        if new.agents.len() > MAX_AGENTS {
            return Err(format!("En çok {MAX_AGENTS} ajan tutulabilir."));
        }
        if new.agents.iter().map(|a| a.text.len()).sum::<usize>() > MAX_AGENTS_BYTES {
            return Err(format!(
                "Ajan dosyaları birlikte en çok {} KB olabilir.",
                MAX_AGENTS_BYTES / 1024
            ));
        }
        Ok((new, left_out))
    }

    /// The text the form shows for a field.
    pub fn shown(&self, name: &str) -> String {
        match name {
            "GATEWAY" => self.gateway.clone(),
            "MODEL" => self.model.clone(),
            "SIDE_MODEL" => self.side_model.clone(),
            "MODEL_WINDOW" if self.model_window == 0 => String::new(),
            "MODEL_WINDOW" => self.model_window.to_string(),
            "CHAT_COMPLETIONS_IMAGE_MODELS" => self.chat_completions_image_models.join(", "),
            "JIRA_URL" => self.jira_url.clone(),
            "BITBUCKET_URL" => self.bitbucket_url.clone(),
            "CONFLUENCE_URL" => self.confluence_url.clone(),
            "BUG_REPORT_TO" => self.bug_report_to.clone(),
            "AGENT_PROJECTS" => self.agent_projects.join(", "),
            "AGENT_MARKERS" => self.agent_markers.join(", "),
            _ => String::new(),
        }
    }
}

/// The fields of the form in their order: the name, which is the one in `organization.env` after its
/// prefix, the label and what it is for.
pub const FIELDS: [(&str, &str, &str); 11] = [
    (
        "GATEWAY",
        "Model sunucusu",
        "Yeni kurulan uygulama bu adresle başlar; kişi yalnızca kendi anahtarını girer.",
    ),
    (
        "MODEL",
        "Model",
        "Yeni kurulan uygulamanın kullanacağı model.",
    ),
    (
        "SIDE_MODEL",
        "Yardımcı model",
        "Başlık ve özet gibi küçük işler için daha ucuz model.",
    ),
    (
        "MODEL_WINDOW",
        "Modelin bağlam penceresi (token)",
        "Yalnızca model sunucusu bunu kendisi söylemiyorsa gerekir.",
    ),
    (
        "CHAT_COMPLETIONS_IMAGE_MODELS",
        "Resimleri chat completions ile alan modeller",
        "Virgülle ayırın.",
    ),
    ("JIRA_URL", "Jira adresi", ""),
    ("BITBUCKET_URL", "Bitbucket adresi", ""),
    ("CONFLUENCE_URL", "Confluence adresi", ""),
    (
        "BUG_REPORT_TO",
        "Hata bildirimlerinin gideceği e-posta",
        "Boşsa bildirimler GitHub'da herkese açık bir kayıt olarak açılır.",
    ),
    (
        "AGENT_PROJECTS",
        "Ajanların sunulacağı proje klasörleri",
        "Klasör adları, virgülle ayırın.",
    ),
    (
        "AGENT_MARKERS",
        "Ajanların sunulacağı projeyi tanıtan dosyalar",
        "Hepsi birden bulunan klasör kurumun projesi sayılır. Virgülle ayırın.",
    ),
];

fn about(name: &str, why: &str) -> String {
    let label = FIELDS
        .iter()
        .find(|(field, _, _)| *field == name)
        .map_or(name, |(_, label, _)| *label);
    format!("{label}: {why}.")
}

/// The lines of an `organization.env`, by their names without the prefix, and the names of the lines
/// this server has no use for (the office's own address among them: whoever reads these has it).
fn read_env(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut values = Vec::new();
    let mut unknown = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let value = ['"', '\'']
            .into_iter()
            .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
            .unwrap_or(value);
        match key.strip_prefix(PREFIX) {
            Some(name) if FIELDS.iter().any(|(field, _, _)| *field == name) => {
                values.push((name.to_owned(), value.to_owned()));
            }
            _ => unknown.push(key.chars().take(60).collect()),
        }
    }
    (values, unknown)
}

/// An address as it is kept: http(s) with a host, no user name, query or fragment, no trailing slash.
fn address(text: &str) -> Result<String, String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let lower = text.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .ok_or("http:// ya da https:// ile başlayan bir adres bekleniyor")?;
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    if host.is_empty()
        || text.len() > MAX_ADDRESS
        || text.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '@' | '?' | '#' | '"' | '<' | '>' | '\\')
        })
    {
        return Err("adres geçersiz; içinde kullanıcı adı, soru işareti ya da # olamaz".into());
    }
    Ok(text.trim_end_matches('/').to_owned())
}

/// One mail address, or none.
fn mail(text: &str) -> Result<String, String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let whole = text.split_once('@').is_some_and(|(name, host)| {
        !name.is_empty() && host.contains('.') && !host.contains('@') && !host.ends_with('.')
    });
    let plain = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '-' | '_' | '+'));
    if !whole || !plain || text.len() > 254 {
        return Err("tek bir e-posta adresi bekleniyor".into());
    }
    Ok(text.to_owned())
}

fn list(text: &str) -> Result<Vec<String>, String> {
    let entries: Vec<String> = text
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect();
    if entries.len() > MAX_ENTRIES
        || entries
            .iter()
            .any(|entry| entry.len() > MAX_ENTRY || entry.chars().any(char::is_control))
    {
        return Err(format!("en çok {MAX_ENTRIES} kısa ad yazılabilir"));
    }
    Ok(entries)
}

fn agent_of(name: &str, text: &str) -> Result<Agent, String> {
    let named = !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !named {
        return Err(format!(
            "{name}.md: ajanın adı küçük harf, rakam ve tireden oluşmalı."
        ));
    }
    if !text.starts_with("---") || !text.contains("description:") {
        return Err(format!(
            "{name}.md bir ajan dosyası değil: --- ile başlamalı ve description satırı olmalı."
        ));
    }
    if text.len() > MAX_AGENT_BYTES {
        return Err(format!(
            "{name}.md en çok {} KB olabilir.",
            MAX_AGENT_BYTES / 1024
        ));
    }
    Ok(Agent {
        name: name.to_owned(),
        text: text.to_owned(),
    })
}

/// A file the admin chose on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// The boundary of a `multipart/form-data` content type; `None` for any other.
pub fn boundary(content_type: &str) -> Option<&str> {
    let (kind, rest) = content_type.split_once(';')?;
    if !kind.trim().eq_ignore_ascii_case("multipart/form-data") {
        return None;
    }
    rest.split(';')
        .find_map(|part| {
            let (name, value) = part.trim().split_once('=')?;
            name.eq_ignore_ascii_case("boundary")
                .then(|| value.trim_matches('"'))
        })
        .filter(|boundary| (1..=70).contains(&boundary.len()))
}

/// A `multipart/form-data` body as its fields and its files. A body that is not well formed gives the
/// parts read until then, so its form token is missing and the form is refused.
pub fn parts(body: &[u8], boundary: &str) -> (Vec<(String, String)>, Vec<Upload>) {
    let (mut fields, mut files) = (Vec::new(), Vec::new());
    let first = format!("--{boundary}");
    let next = format!("\r\n--{boundary}");
    let Some(start) = find(body, first.as_bytes()) else {
        return (fields, files);
    };
    let mut rest = &body[start + first.len()..];
    // "--" after a boundary is the end of the body.
    while let Some(part) = rest.strip_prefix(b"\r\n") {
        let (Some(head_end), Some(end)) = (find(part, b"\r\n\r\n"), find(part, next.as_bytes()))
        else {
            break;
        };
        if head_end > end {
            break;
        }
        let head = String::from_utf8_lossy(&part[..head_end]);
        let content = part.get(head_end + 4..end).unwrap_or_default();
        rest = &part[end + next.len()..];
        let Some(disposition) = head.lines().find(|line| {
            line.to_ascii_lowercase()
                .starts_with("content-disposition:")
        }) else {
            continue;
        };
        let Some(name) = quoted(disposition, "name") else {
            continue;
        };
        match quoted(disposition, "filename") {
            Some(file) => files.push(Upload {
                name: file,
                bytes: content.to_vec(),
            }),
            None => fields.push((name, String::from_utf8_lossy(content).into_owned())),
        }
    }
    (fields, files)
}

fn find(text: &[u8], wanted: &[u8]) -> Option<usize> {
    text.windows(wanted.len()).position(|part| part == wanted)
}

/// The quoted value called `name` of a `Content-Disposition` line.
fn quoted(line: &str, name: &str) -> Option<String> {
    let start = line.find(&format!("; {name}=\""))? + name.len() + 4;
    let value = &line[start..];
    Some(value[..value.find('"')?].to_owned())
}

impl crate::state::State {
    pub fn organization(&self) -> &Organization {
        &self.organization
    }

    /// Puts `new` in the place of the organization's settings, with one line in the admin's log that
    /// names no value. Every app takes them after its next presence.
    pub fn set_organization(&mut self, new: Organization, now: u64) -> bool {
        if new == self.organization {
            return false;
        }
        let what = if new.is_empty() {
            "Kurum ayarları silindi.".to_owned()
        } else {
            format!(
                "Kurum ayarları değişti: {} alan dolu, {} ajan.",
                FIELDS
                    .iter()
                    .filter(|(name, _, _)| !new.shown(name).is_empty())
                    .count(),
                new.agents.len()
            )
        };
        self.organization_version = new.version();
        self.organization = new;
        self.note_act("", what, now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENV: &str = "\u{feff}# Acme\r\nAI_BRIDGE_ORG_GATEWAY=https://gateway.example.com/v1/\r\nAI_BRIDGE_ORG_MODEL=\"Acme-Large\"\r\nAI_BRIDGE_ORG_MODEL_WINDOW=200000\r\nAI_BRIDGE_ORG_JIRA_URL=https://jira.example.com/jira\r\nAI_BRIDGE_ORG_AGENT_PROJECTS=acme-app, acme-map\r\nAI_BRIDGE_ORG_OFFICE_URL=http://office.example.com:7420\r\nSOME_SECRET_KEY=abc\r\n";
    const AGENT: &str = "---\ndescription: Knows Acme's code.\n---\nRead first.\n";

    fn upload(name: &str, text: &str) -> Upload {
        Upload {
            name: name.into(),
            bytes: text.as_bytes().to_vec(),
        }
    }

    #[test]
    fn the_files_of_an_organization_build_become_its_settings() {
        let (settings, left_out) = Organization::default()
            .with_files(&[
                upload("organization.env", ENV),
                upload("agents/acme-expert.md", AGENT),
                upload("notes.txt", "x"),
            ])
            .unwrap();
        assert_eq!(settings.gateway, "https://gateway.example.com/v1");
        assert_eq!(settings.model, "Acme-Large");
        assert_eq!(settings.model_window, 200_000);
        assert_eq!(settings.jira_url, "https://jira.example.com/jira");
        assert_eq!(settings.agent_projects, ["acme-app", "acme-map"]);
        assert_eq!(settings.agents.len(), 1);
        assert_eq!(settings.agents[0].name, "acme-expert");
        // Nothing the server has no field for is kept, and the admin is told its name only.
        assert_eq!(
            left_out,
            ["AI_BRIDGE_ORG_OFFICE_URL", "SOME_SECRET_KEY", "notes.txt"]
        );
        assert!(!serde_json::to_string(&settings).unwrap().contains("abc"));

        // A later file gives the values anew and leaves the agents.
        let (later, _) = settings
            .with_files(&[upload("organization.env", "AI_BRIDGE_ORG_MODEL=Acme-Next")])
            .unwrap();
        assert_eq!(
            (later.model.as_str(), later.gateway.as_str()),
            ("Acme-Next", "")
        );
        assert_eq!(later.agents, settings.agents);
        // An agent alone leaves the values, and the same name replaces it.
        let (again, _) = settings
            .with_files(&[upload(
                "C:\\org\\acme-expert.md",
                &AGENT.replace("first", "last"),
            )])
            .unwrap();
        assert_eq!(again.gateway, settings.gateway);
        assert_eq!(again.agents.len(), 1);
        assert!(again.agents[0].text.contains("last"));
    }

    #[test]
    fn a_file_or_value_that_cannot_be_used_changes_nothing_and_is_named() {
        let none = Organization::default();
        for (name, text, named) in [
            (
                "organization.env",
                "AI_BRIDGE_ORG_JIRA_URL=jira.example.com",
                "Jira",
            ),
            (
                "organization.env",
                "AI_BRIDGE_ORG_JIRA_URL=https://me:pw@jira.example.com",
                "Jira",
            ),
            (
                "organization.env",
                "AI_BRIDGE_ORG_GATEWAY=https://",
                "Model sunucusu",
            ),
            (
                "organization.env",
                "AI_BRIDGE_ORG_MODEL_WINDOW=many",
                "bağlam",
            ),
            (
                "organization.env",
                "AI_BRIDGE_ORG_BUG_REPORT_TO=a@example.com;b@example.com",
                "e-posta",
            ),
            ("organization.env", "MODEL=x", "organization.env"),
            ("Acme Expert.md", AGENT, "Acme Expert.md"),
            ("acme.md", "# notes", "acme.md"),
            ("readme.txt", "x", "organization.env"),
        ] {
            let error = none.with_files(&[upload(name, text)]).unwrap_err();
            assert!(error.contains(named), "{name}: {error}");
        }
        assert!(none.with_files(&[]).is_err());
        let not_text = Upload {
            name: "organization.env".into(),
            bytes: vec![0xff, 0xfe, 0x41, 0],
        };
        assert!(none.with_files(&[not_text]).is_err());
    }

    #[test]
    fn the_version_follows_the_settings_and_is_empty_without_any() {
        let mut settings = Organization::default();
        assert_eq!(settings.version(), "");
        settings.jira_url = "https://jira.example.com".into();
        let first = settings.version();
        assert_eq!(first.len(), 32);
        assert_eq!(settings.clone().version(), first);
        settings.agents.push(Agent {
            name: "a".into(),
            text: AGENT.into(),
        });
        assert_ne!(settings.version(), first);
    }

    #[test]
    fn a_multipart_form_gives_its_fields_and_files() {
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\ntoken\r\n--XyZ\r\nContent-Disposition: form-data; name=\"files\"; filename=\"organization.env\"\r\nContent-Type: application/octet-stream\r\n\r\nA=1\r\nB=2\r\n\r\n--XyZ\r\nContent-Disposition: form-data; name=\"files\"; filename=\"\"\r\n\r\n\r\n--XyZ--\r\n";
        let kind = "multipart/form-data; boundary=XyZ";
        let (fields, files) = parts(body, boundary(kind).unwrap());
        assert_eq!(fields, [("csrf".to_owned(), "token".to_owned())]);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0], upload("organization.env", "A=1\r\nB=2\r\n"));
        assert_eq!(files[1].name, "");
        assert_eq!(boundary("application/x-www-form-urlencoded"), None);
        assert_eq!(boundary("text/plain; boundary=x"), None);
        // Cut short or no body of this kind: nothing made up, no panic.
        for cut in 0..body.len() {
            parts(&body[..cut], "XyZ");
        }
        assert_eq!(parts(b"hello", "XyZ"), (Vec::new(), Vec::new()));
    }
}
