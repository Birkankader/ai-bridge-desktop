//! What a build made for one organization carries beside the app (AGENTS.md "Organization builds"):
//! the model gateway a new profile starts on and the models of that gateway it starts with, its Jira,
//! Bitbucket and Confluence servers, its office server, the address bug reports go to, and its own agents with the
//! projects they are offered in.
//!
//! `scripts/build.sh` loads them from `desktop/organization/`, a folder git ignores, into the
//! environment of every command it runs (`organization.env` like a `.env` file; `agents/` through
//! `AI_BRIDGE_ORG_AGENTS`), and they are compiled in. A build without that folder carries none of
//! them, so the public source names no organization: a new profile has no endpoint and
//! no model, Jira, Bitbucket, Confluence and the office have no address until the user types one, and a bug report
//! says that the build has no address to send it to.
//!
//! Unit tests build as an organization with example values, whatever the environment holds, so the
//! paths an organization build takes stay tested and no test depends on a local folder.

use std::path::Path;

#[cfg(not(test))]
const fn given(value: Option<&'static str>) -> &'static str {
    match value {
        Some(value) => value,
        None => "",
    }
}

/// The model endpoint a new native profile starts on (`AI_BRIDGE_ORG_GATEWAY`); empty for none.
#[cfg(not(test))]
pub const GATEWAY: &str = given(option_env!("AI_BRIDGE_ORG_GATEWAY"));
#[cfg(test)]
pub const GATEWAY: &str = "https://gateway.example.com/api/v1/chat/completions";

/// The model a new native profile starts with on that gateway (`AI_BRIDGE_ORG_MODEL`); empty for none.
#[cfg(not(test))]
pub const MODEL: &str = given(option_env!("AI_BRIDGE_ORG_MODEL"));
#[cfg(test)]
pub const MODEL: &str = "Acme-Large";

/// Its cheaper sibling for small requests (`AI_BRIDGE_ORG_SIDE_MODEL`); empty for none.
#[cfg(not(test))]
pub const SIDE_MODEL: &str = given(option_env!("AI_BRIDGE_ORG_SIDE_MODEL"));
#[cfg(test)]
pub const SIDE_MODEL: &str = "Acme-Small";

/// The context window of [`MODEL`] in tokens, for a gateway that does not name it
/// (`AI_BRIDGE_ORG_MODEL_WINDOW`); empty for unknown.
#[cfg(not(test))]
const MODEL_WINDOW: &str = given(option_env!("AI_BRIDGE_ORG_MODEL_WINDOW"));
#[cfg(test)]
const MODEL_WINDOW: &str = "1000000";

/// The models whose images the gateway reads only on `/v1/chat/completions`, separated by commas
/// (`AI_BRIDGE_ORG_CHAT_COMPLETIONS_IMAGE_MODELS`): what the setting `chatCompletionsImageModels`
/// starts with.
#[cfg(not(test))]
const CHAT_COMPLETIONS_IMAGE_MODELS: &str =
    given(option_env!("AI_BRIDGE_ORG_CHAT_COMPLETIONS_IMAGE_MODELS"));
#[cfg(test)]
const CHAT_COMPLETIONS_IMAGE_MODELS: &str = "Acme-Large, Acme-Small";

/// The Jira server used while the user has neither saved nor cleared an address
/// (`AI_BRIDGE_ORG_JIRA_URL`); empty for none.
#[cfg(not(test))]
pub const JIRA_URL: &str = given(option_env!("AI_BRIDGE_ORG_JIRA_URL"));
#[cfg(test)]
pub const JIRA_URL: &str = "https://jira.example.com";

/// The same for Bitbucket (`AI_BRIDGE_ORG_BITBUCKET_URL`); empty for none.
#[cfg(not(test))]
pub const BITBUCKET_URL: &str = given(option_env!("AI_BRIDGE_ORG_BITBUCKET_URL"));
#[cfg(test)]
pub const BITBUCKET_URL: &str = "https://bitbucket.example.com";

/// The same for Confluence (`AI_BRIDGE_ORG_CONFLUENCE_URL`); empty for none.
#[cfg(not(test))]
pub const CONFLUENCE_URL: &str = given(option_env!("AI_BRIDGE_ORG_CONFLUENCE_URL"));
#[cfg(test)]
pub const CONFLUENCE_URL: &str = "https://confluence.example.com";

/// The office server every install connects to while the user set no address of their own
/// (`AI_BRIDGE_ORG_OFFICE_URL`, such as `http://office.example.com:7420`); empty for none. Unit tests
/// have none: an office with an address connects to it by itself, and no test may ask a real host.
#[cfg(not(test))]
pub const OFFICE_URL: &str = given(option_env!("AI_BRIDGE_ORG_OFFICE_URL"));
#[cfg(test)]
pub const OFFICE_URL: &str = "";

/// Where every bug report goes (`AI_BRIDGE_ORG_BUG_REPORT_TO`); empty when the build has no address
/// and its reports become issues on GitHub (`bug_report::issue`).
#[cfg(not(test))]
pub const BUG_REPORT_TO: &str = given(option_env!("AI_BRIDGE_ORG_BUG_REPORT_TO"));
#[cfg(test)]
pub const BUG_REPORT_TO: &str = "reports@example.com";

/// The folder names of the projects in which a chat offers the organization's agents, separated by
/// commas (`AI_BRIDGE_ORG_AGENT_PROJECTS`). With [`AGENT_MARKERS`] also empty, every project.
#[cfg(not(test))]
const AGENT_PROJECTS: &str = given(option_env!("AI_BRIDGE_ORG_AGENT_PROJECTS"));
#[cfg(test)]
const AGENT_PROJECTS: &str = "acme-desk,açme-desk";

/// Files, relative to a folder, that together make that folder one of the organization's projects
/// whatever its name, separated by commas (`AI_BRIDGE_ORG_AGENT_MARKERS`).
#[cfg(not(test))]
const AGENT_MARKERS: &str = given(option_env!("AI_BRIDGE_ORG_AGENT_MARKERS"));
#[cfg(test)]
const AGENT_MARKERS: &str = "desk-core/pom.xml,desk-app/pom.xml";

/// The organization's own agents, `(name, file text)` in name order: every `<name>.md` of the folder
/// `AI_BRIDGE_ORG_AGENTS` names, compiled in by `build.rs`.
#[cfg(not(test))]
pub const AGENTS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/organization_agents.rs"));
#[cfg(test)]
pub const AGENTS: &[(&str, &str)] = &[(
    "acme-desk-build",
    "---\ndescription: Checks the build of the Acme desk modules.\n---\n# Acme desk build\n\nRead the root POM first.\n",
)];

/// The window of `model` when it is [`MODEL`], whichever way the user capitalizes it, and the build
/// knows one.
pub fn window_of(model: &str) -> Option<i64> {
    window_in(model, MODEL, MODEL_WINDOW)
}

fn window_in(model: &str, own: &str, window: &str) -> Option<i64> {
    let model = model.trim();
    if model.is_empty() || !model.eq_ignore_ascii_case(own.trim()) {
        return None;
    }
    window.trim().parse().ok().filter(|window| *window > 0)
}

/// What the setting `chatCompletionsImageModels` starts with.
pub fn chat_completions_image_models() -> Vec<&'static str> {
    list(CHAT_COMPLETIONS_IMAGE_MODELS).collect()
}

/// Whether a chat in `project` offers the organization's agents.
pub fn offers_its_agents_in(project: &Path) -> bool {
    is_its_project(project, AGENT_PROJECTS, AGENT_MARKERS)
}

/// `project` or a folder above it has one of the `names` (compared without case, a Turkish dotted
/// capital I read as `i`), or holds every one of the `markers`. With neither, every project is one.
fn is_its_project(project: &Path, names: &str, markers: &str) -> bool {
    let names = list(names).map(folded).collect::<Vec<_>>();
    let markers = list(markers).collect::<Vec<_>>();
    if names.is_empty() && markers.is_empty() {
        return true;
    }
    project.ancestors().any(|dir| {
        dir.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| names.contains(&folded(name)))
            || (!markers.is_empty() && markers.iter().all(|marker| dir.join(marker).is_file()))
    })
}

fn list(values: &str) -> impl Iterator<Item = &str> {
    values
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn folded(name: &str) -> String {
    name.replace('İ', "i").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_the_organizations_by_its_folder_name_or_its_markers() {
        let home = tempfile::tempdir().unwrap();
        assert!(!offers_its_agents_in(home.path()));
        // By name, at any depth below it, whatever the case.
        assert!(offers_its_agents_in(
            &home.path().join("ACME-desk/src/main")
        ));
        assert!(offers_its_agents_in(&home.path().join("AÇME-DESK")));
        // By its markers, all of them.
        std::fs::create_dir(home.path().join("desk-core")).unwrap();
        std::fs::write(home.path().join("desk-core/pom.xml"), "").unwrap();
        assert!(!offers_its_agents_in(home.path()));
        std::fs::create_dir(home.path().join("desk-app")).unwrap();
        std::fs::write(home.path().join("desk-app/pom.xml"), "").unwrap();
        assert!(offers_its_agents_in(&home.path().join("desk-app")));
    }

    #[test]
    fn only_the_builds_own_model_has_the_builds_window() {
        assert_eq!(window_of(" acme-LARGE "), Some(1_000_000));
        assert_eq!(window_of("other"), None);
        assert_eq!(window_in("m", "m", ""), None);
        assert_eq!(window_in("m", "m", "0"), None);
        // A build for no organization names no model, and a profile without one has no window.
        assert_eq!(window_in("", "", "1000"), None);
    }

    #[test]
    fn a_turkish_dotted_capital_i_matches_a_plain_i() {
        assert!(is_its_project(Path::new("/w/İZMİR-APP"), "izmir-app", ""));
    }

    #[test]
    fn without_names_or_markers_every_project_is_the_organizations() {
        assert!(is_its_project(Path::new("/anywhere"), "", ""));
        assert!(is_its_project(Path::new("/anywhere"), " , ", ""));
        assert!(!is_its_project(Path::new("/anywhere"), "acme", ""));
    }
}
