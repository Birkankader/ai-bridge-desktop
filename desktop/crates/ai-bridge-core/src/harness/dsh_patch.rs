//! The model providers a dsh user set up, carried into the `acp` profile the app runs.
//!
//! Ports `backend/src/core/features/dsh-provider-patch.ts` and its tests.
//!
//! dsh writes the providers added on its Models page ("Custom model API", a DeepSeek endpoint, the
//! default model) into the `cordis.patch.yml` of the profile that was running, usually `web`. The
//! app starts dsh with `--profile acp`, whose own patch is empty and whose acp bundle pins the chat
//! to `deepseek-official`, so a user with only a corporate endpoint gets "no API key for provider
//! route deepseek-official" although `pnpm dsh` works.
//!
//! So the app copies those rows, unedited, into a patch file of its own and hands it to dsh with the
//! launcher's `--patch` flag, plus an `acp` row that starts chats on the user's default model.
//! Nothing under `DSH_HOME` is written; credentials stay in dsh's own store, which every profile
//! shares.
//!
//! The Node code used the `yaml` package's document model; the rows here are `serde_yaml_ng`
//! values, copied and written back whole (their tags and nesting stay; comments inside a row do not
//! survive, which no consumer reads).

use crate::cli::Env;
use serde_json::{Map, Value};
use serde_yaml_ng::{Mapping, Value as Yaml};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The base-bundle rows that hold provider routes and the default model (`PROVIDER_ROWS`).
const PROVIDER_ROWS: [&str; 6] = [
    "llm",
    "llm-retry",
    "llm-pi-ai",
    "llm-deepseek",
    "llm-deepseek-account",
    "agent-default-model",
];
const PATCH_FILENAME: &str = "cordis.patch.yml";
const ACP_PROFILE: &str = "acp";
/// The routes the base bundle's DeepSeek adapters register in every profile.
const BASE_ROUTES: [&str; 2] = ["deepseek-official", "deepseek-account"];

/// What [`dsh_provider_patch`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DshProviderPatch {
    /// The patch file to pass with `--patch`.
    pub file: PathBuf,
    /// The profile patch the rows were copied from; absent when only the model pin was needed.
    pub source: Option<PathBuf>,
    /// The model chats start on, when one was chosen: `(provider, model)`.
    pub selection: Option<(String, String)>,
}

/// `$DSH_HOME`, as dsh resolves it: the environment variable, else `~/.dsh` (`dshHome`).
pub fn dsh_home(env: &Env, home: &Path) -> PathBuf {
    match env.get("DSH_HOME").map(str::trim).filter(|v| !v.is_empty()) {
        Some(configured) => std::path::absolute(configured).unwrap_or_else(|_| configured.into()),
        None => home.join(".dsh"),
    }
}

/// The rows of a patch file, in file order, by id. A later row with the same id replaces the earlier
/// one where it stood (a JavaScript `Map`).
type Rows = Vec<(String, Mapping)>;

fn rows_get<'a>(rows: &'a Rows, id: &str) -> Option<&'a Mapping> {
    rows.iter().find(|(key, _)| key == id).map(|(_, row)| row)
}

/// The top-level rows of a patch file by id; empty when it is missing or unreadable.
fn patch_rows(file: &Path) -> Rows {
    let mut rows: Rows = Vec::new();
    let Ok(text) = std::fs::read_to_string(file) else {
        return rows;
    };
    let Ok(Yaml::Sequence(items)) = serde_yaml_ng::from_str::<Yaml>(&text) else {
        return rows;
    };
    for item in items {
        let Yaml::Mapping(map) = item else { continue };
        let Some(id) = map.get("id").and_then(Yaml::as_str).map(str::to_owned) else {
            continue;
        };
        match rows.iter_mut().find(|(key, _)| *key == id) {
            Some(existing) => existing.1 = map,
            None => rows.push((id, map)),
        }
    }
    rows
}

/// `row.toJSON()`: a tagged value is its inner value, a key that is not text is its text.
fn to_json(value: &Yaml) -> Value {
    match value {
        Yaml::Null => Value::Null,
        Yaml::Bool(flag) => Value::Bool(*flag),
        Yaml::Number(number) => serde_json::to_value(number).unwrap_or(Value::Null),
        Yaml::String(text) => Value::String(text.clone()),
        Yaml::Sequence(items) => Value::Array(items.iter().map(to_json).collect()),
        Yaml::Mapping(map) => Value::Object(mapping_to_json(map)),
        Yaml::Tagged(tagged) => to_json(&tagged.value),
    }
}

fn mapping_to_json(map: &Mapping) -> Map<String, Value> {
    map.iter()
        .map(|(key, value)| {
            let key = match key {
                Yaml::String(text) => text.clone(),
                other => match to_json(other) {
                    Value::String(text) => text,
                    other => other.to_string(),
                },
            };
            (key, to_json(value))
        })
        .collect()
}

/// A row's `config`, when it is an object (`rowConfig`).
fn row_config(row: Option<&Mapping>) -> Option<Map<String, Value>> {
    match mapping_to_json(row?).remove("config") {
        Some(Value::Object(config)) => Some(config),
        _ => None,
    }
}

/// A row that changes something: a config or a disabled flag, on a base-bundle package
/// (`carriesSettings`).
fn carries_settings(row: &Mapping) -> bool {
    let fields = mapping_to_json(row);
    if let Some(name) = fields.get("name") {
        if !name
            .as_str()
            .is_some_and(|name| name.starts_with("@deepseek-ai/"))
        {
            return false;
        }
    }
    if fields.contains_key("disabled") {
        return true;
    }
    let config = match fields.get("config") {
        Some(Value::Object(config)) => config,
        Some(Value::Array(_)) => return true, // an array has no `providers`
        _ => return false,
    };
    match config.get("providers") {
        None => true,
        Some(Value::Object(providers)) => !providers.is_empty(),
        Some(Value::Array(providers)) => !providers.is_empty(),
        Some(_) => false,
    }
}

/// The provider rows of one profile's patch that would change an acp launch.
fn provider_rows_of(file: &Path) -> Rows {
    let rows = patch_rows(file);
    PROVIDER_ROWS
        .iter()
        .filter_map(|id| {
            let row = rows_get(&rows, id)?;
            carries_settings(row).then(|| ((*id).to_owned(), row.clone()))
        })
        .collect()
}

/// The profile patch holding the user's providers: the most recently saved one that has any.
fn source_profile(home: &Path) -> Option<(PathBuf, Rows)> {
    let mut names: Vec<String> = std::fs::read_dir(home.join("profiles"))
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    names.sort();
    let mut best: Option<(PathBuf, Rows, std::time::SystemTime)> = None;
    for name in names {
        if name == ACP_PROFILE {
            continue;
        }
        let file = home.join("profiles").join(&name).join(PATCH_FILENAME);
        let Ok(mtime) = std::fs::metadata(&file).and_then(|meta| meta.modified()) else {
            continue;
        };
        if best.as_ref().is_some_and(|(_, _, newest)| mtime <= *newest) {
            continue;
        }
        let rows = provider_rows_of(&file);
        if !rows.is_empty() {
            best = Some((file, rows, mtime));
        }
    }
    best.map(|(file, rows, _)| (file, rows))
}

/// The routes a provider row set registers, with the models a chat can start on (`routes`).
fn routes(pi_ai: Option<&Map<String, Value>>) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = BASE_ROUTES
        .iter()
        .map(|route| ((*route).to_owned(), Vec::new()))
        .collect();
    let Some(Value::Object(providers)) = pi_ai.and_then(|config| config.get("providers")) else {
        return found;
    };
    for (route, profile) in providers {
        let ids: Vec<String> = match profile.get("models") {
            Some(Value::Array(models)) => models
                .iter()
                .filter_map(|model| model.get("id")?.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        };
        match found.iter_mut().find(|(known, _)| known == route) {
            Some(existing) => existing.1 = ids,
            None => found.push((route.clone(), ids)),
        }
    }
    found
}

/// The model acp chats start on: the user's default model when its route exists in acp, else the
/// first model of the first custom route. None means acp keeps its own pin (`deepseek-official`).
fn choose_selection(
    defaults: Option<&Map<String, Value>>,
    available: &[(String, Vec<String>)],
) -> Option<(String, String)> {
    let provider = defaults
        .and_then(|d| d.get("provider"))
        .and_then(Value::as_str);
    let model = defaults
        .and_then(|d| d.get("model"))
        .and_then(Value::as_str);
    if let (Some(provider), Some(model)) = (provider, model) {
        if available.iter().any(|(route, _)| route == provider) {
            return Some((provider.to_owned(), model.to_owned()));
        }
    }
    available
        .iter()
        .find_map(|(route, models)| models.first().map(|model| (route.clone(), model.clone())))
}

/// Writes `text` to `file` unless it is already there, so a reading launch never sees a
/// half-written file (`writeOnce`).
fn write_once(file: &Path, text: &str) -> std::io::Result<()> {
    if file.exists() {
        return Ok(());
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, file)
}

/// The patch that carries the user's dsh providers into an acp launch, written under `out_dir`;
/// `None` when there is nothing to carry: no providers anywhere, or the user set the acp profile up
/// itself.
///
/// Mirrors the layering of the profile the rows come from: a row the home patch
/// (`$DSH_HOME/cordis.patch.yml`) or the acp profile's own patch already sets is left to them, since
/// `--patch` would otherwise outrank both. Providers that live in the home patch reach acp on their
/// own; only the model pin is added.
pub fn dsh_provider_patch(out_dir: &Path, env: &Env, home: &Path) -> Option<DshProviderPatch> {
    let dsh = dsh_home(env, home);
    let source = source_profile(&dsh);
    let source_rows: Rows = source
        .as_ref()
        .map(|(_, rows)| rows.clone())
        .unwrap_or_default();
    let home_rows = patch_rows(&dsh.join(PATCH_FILENAME));
    let acp_rows = patch_rows(&dsh.join("profiles").join(ACP_PROFILE).join(PATCH_FILENAME));

    let effective = |id: &str| {
        row_config(
            rows_get(&home_rows, id)
                .or_else(|| rows_get(&acp_rows, id))
                .or_else(|| rows_get(&source_rows, id)),
        )
    };
    let available = routes(effective("llm-pi-ai").as_ref());
    // A default model on a route only that profile's plugins provide (a subscription) would fail in
    // acp.
    let default_route =
        row_config(rows_get(&source_rows, "agent-default-model")).and_then(|config| {
            config
                .get("provider")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let copied: Vec<&Mapping> = source_rows
        .iter()
        .filter(|(id, _)| {
            rows_get(&home_rows, id).is_none()
                && rows_get(&acp_rows, id).is_none()
                && (id != "agent-default-model"
                    || default_route
                        .as_deref()
                        .is_some_and(|route| available.iter().any(|(known, _)| known == route)))
        })
        .map(|(_, row)| row)
        .collect();
    let selection = if rows_get(&home_rows, ACP_PROFILE).is_some()
        || rows_get(&acp_rows, ACP_PROFILE).is_some()
    {
        None
    } else {
        choose_selection(effective("agent-default-model").as_ref(), &available)
    };
    if copied.is_empty() && selection.is_none() {
        return None;
    }

    let mut doc: Vec<Yaml> = copied
        .iter()
        .map(|row| Yaml::Mapping((*row).clone()))
        .collect();
    if let Some((provider, model)) = &selection {
        let mut config = Mapping::new();
        config.insert(Yaml::from("provider"), Yaml::from(provider.as_str()));
        config.insert(Yaml::from("model"), Yaml::from(model.as_str()));
        let mut row = Mapping::new();
        row.insert(Yaml::from("id"), Yaml::from(ACP_PROFILE));
        row.insert(Yaml::from("config"), Yaml::Mapping(config));
        doc.push(Yaml::Mapping(row));
    }
    let origin = match (&source, copied.is_empty()) {
        (Some((file, _)), false) => {
            format!("provider rows copied from\n# {}", file.display())
        }
        _ => format!(
            "the default model from\n# {}",
            dsh.join(PATCH_FILENAME).display()
        ),
    };
    let body = serde_yaml_ng::to_string(&Yaml::Sequence(doc)).ok()?;
    let text = format!("# Written by AI Bridge for `dsh --profile acp`: {origin}\n{body}");

    let digest = Sha256::digest(text.as_bytes());
    let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let file = out_dir.join(format!("providers-{}.patch.yml", &hash[..12]));
    write_once(&file, &text).ok()?;
    Some(DshProviderPatch {
        file,
        source: match (&source, copied.is_empty()) {
            (Some((file, _)), false) => Some(file.clone()),
            _ => None,
        },
        selection,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    /// What the dsh web Models page saves after "Custom model API" and a default model.
    const WEB_PATCH: &str = "- id: ui-settings-general
  name: \"@deepseek-ai/dsh-client-ui-settings-general\"
  config:
    welcomeNoticeVersion: 2026-09-28.1
- id: llm-pi-ai
  name: \"@deepseek-ai/dsh-llm-pi-ai\"
  config:
    providers:
      corp:
        displayName: Corp Gateway
        api: openai-completions
        baseURL: https://llm.corp.example/v1
        apiKeyEnv: CORP_API_KEY
        models:
          - id: corp-coder
          - id: corp-chat
- id: agent-default-model
  name: \"@deepseek-ai/dsh-agent-default-model\"
  config:
    provider: corp
    model: corp-chat
    reasoningEffort: high
- id: llm-subscriptions
  name: dsh-plugin-subscriptions
  config:
    providers: [ claude, codex ]
- id: session-persistence-jsonl
  config:
    root: !!js dshHomePath('sessions')
";

    struct Fixture {
        root: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                root: tempfile::tempdir().unwrap(),
            }
        }

        fn dsh(&self) -> PathBuf {
            self.root.path().join(".dsh")
        }

        fn out(&self) -> PathBuf {
            self.root.path().join("out")
        }

        fn write_profile(&self, name: &str, text: &str, mtime: Option<u64>) -> PathBuf {
            let dir = self.dsh().join("profiles").join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join(PATCH_FILENAME);
            std::fs::write(&file, text).unwrap();
            if let Some(seconds) = mtime {
                std::fs::File::options()
                    .write(true)
                    .open(&file)
                    .unwrap()
                    .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
                    .unwrap();
            }
            file
        }

        fn make(&self) -> Option<DshProviderPatch> {
            dsh_provider_patch(&self.out(), &Env::new(), self.root.path())
        }
    }

    fn parse(text: &str) -> Vec<Yaml> {
        match serde_yaml_ng::from_str::<Yaml>(text).unwrap() {
            Yaml::Sequence(items) => items,
            other => panic!("not a sequence: {other:?}"),
        }
    }

    fn ids(text: &str) -> Vec<String> {
        parse(text)
            .iter()
            .map(|row| row.get("id").and_then(Yaml::as_str).unwrap().to_owned())
            .collect()
    }

    #[test]
    fn copies_the_provider_rows_unedited_and_starts_acp_chats_on_the_default_model() {
        let f = Fixture::new();
        let source = f.write_profile("web", WEB_PATCH, None);
        f.write_profile("acp", "[]\n", None);

        let patch = f.make().unwrap();

        assert_eq!(patch.source.as_deref(), Some(source.as_path()));
        assert_eq!(patch.selection, Some(("corp".into(), "corp-chat".into())));
        let text = std::fs::read_to_string(&patch.file).unwrap();
        assert_eq!(ids(&text), ["llm-pi-ai", "agent-default-model", "acp"]);
        let original = parse(WEB_PATCH);
        let rows = parse(&text);
        assert_eq!(rows[0], original[1]);
        assert_eq!(rows[1], original[2]);
        let acp: Yaml =
            serde_yaml_ng::from_str("id: acp\nconfig:\n  provider: corp\n  model: corp-chat\n")
                .unwrap();
        assert_eq!(rows[2], acp);
    }

    #[test]
    fn starts_on_the_first_custom_model_when_the_default_is_on_a_route_acp_does_not_have() {
        let f = Fixture::new();
        f.write_profile(
            "web",
            &WEB_PATCH.replace(
                "provider: corp\n    model: corp-chat",
                "provider: codex\n    model: gpt-6",
            ),
            None,
        );

        let patch = f.make().unwrap();

        assert_eq!(patch.selection, Some(("corp".into(), "corp-coder".into())));
        let text = std::fs::read_to_string(&patch.file).unwrap();
        assert_eq!(ids(&text), ["llm-pi-ai", "acp"]);
    }

    #[test]
    fn keeps_a_deepseek_endpoint_and_the_default_model_on_the_official_route() {
        let f = Fixture::new();
        f.write_profile(
            "web",
            "- id: llm-deepseek
  config:
    baseURL: https://deepseek.corp.example
- id: agent-default-model
  config:
    provider: deepseek-official
    model: deepseek-v4-pro
",
            None,
        );

        assert_eq!(
            f.make().unwrap().selection,
            Some(("deepseek-official".into(), "deepseek-v4-pro".into()))
        );
    }

    #[test]
    fn takes_the_most_recently_saved_profile_that_has_providers() {
        let f = Fixture::new();
        f.write_profile("web", WEB_PATCH, Some(1_000));
        let newer = f.write_profile("mine", &WEB_PATCH.replace("corp", "lab"), Some(2_000));
        f.write_profile("headless", "- id: hmr\n  disabled: true\n", Some(3_000));

        let patch = f.make().unwrap();

        assert_eq!(patch.source.as_deref(), Some(newer.as_path()));
        assert_eq!(patch.selection, Some(("lab".into(), "lab-chat".into())));
    }

    #[test]
    fn leaves_rows_the_home_patch_or_the_acp_profile_already_set_to_them() {
        let f = Fixture::new();
        f.write_profile("web", WEB_PATCH, None);
        std::fs::write(
            f.dsh().join(PATCH_FILENAME),
            "- id: llm-pi-ai\n  config:\n    providers:\n      corp: { api: openai-completions, baseURL: http://h, models: [{ id: corp-chat }] }\n",
        )
        .unwrap();
        f.write_profile(
            "acp",
            "- id: acp\n  config:\n    provider: corp\n    model: corp-coder\n",
            None,
        );

        let patch = f.make().unwrap();

        let text = std::fs::read_to_string(&patch.file).unwrap();
        assert_eq!(ids(&text), ["agent-default-model"]);
        assert_eq!(patch.selection, None);
    }

    #[test]
    fn starts_acp_on_the_default_model_when_the_providers_live_in_the_home_patch() {
        let f = Fixture::new();
        std::fs::create_dir_all(f.dsh()).unwrap();
        std::fs::write(f.dsh().join(PATCH_FILENAME), WEB_PATCH).unwrap();

        let patch = f.make().unwrap();

        assert_eq!(patch.selection, Some(("corp".into(), "corp-chat".into())));
        assert_eq!(patch.source, None);
        let text = std::fs::read_to_string(&patch.file).unwrap();
        let acp: Yaml = serde_yaml_ng::from_str(
            "- id: acp\n  config:\n    provider: corp\n    model: corp-chat\n",
        )
        .unwrap();
        assert_eq!(serde_yaml_ng::from_str::<Yaml>(&text).unwrap(), acp);
    }

    #[test]
    fn is_none_when_no_profile_has_providers() {
        let f = Fixture::new();
        f.write_profile(
            "web",
            "- id: llm-pi-ai\n  config:\n    providers: {}\n",
            None,
        );
        assert_eq!(f.make(), None);
        std::fs::remove_dir_all(f.dsh()).unwrap();
        assert_eq!(f.make(), None);
    }

    #[test]
    fn writes_one_file_per_content_and_reuses_it() {
        let f = Fixture::new();
        f.write_profile("web", WEB_PATCH, None);
        assert_eq!(f.make().unwrap().file, f.make().unwrap().file);
    }

    #[test]
    fn follows_dsh_home() {
        let root = Path::new("home-dir");
        let elsewhere = std::env::temp_dir().join("elsewhere");
        assert_eq!(
            dsh_home(
                &Env::new().with("DSH_HOME", elsewhere.to_string_lossy()),
                root
            ),
            elsewhere
        );
        assert_eq!(dsh_home(&Env::new(), root), root.join(".dsh"));
        // A blank value is no value.
        assert_eq!(
            dsh_home(&Env::new().with("DSH_HOME", "  "), root),
            root.join(".dsh")
        );
    }

    #[test]
    fn a_file_that_is_not_a_list_of_rows_carries_nothing() {
        let f = Fixture::new();
        f.write_profile("web", "providers: {}\n", None);
        assert_eq!(f.make(), None);
        f.write_profile("web", "- [unclosed\n", None);
        assert_eq!(f.make(), None);
    }
}
