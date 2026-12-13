//! What a build made for one organization carries beside the app (AGENTS.md "Organization builds"):
//! the model gateway a new profile starts on, its Jira and Bitbucket servers, the address bug reports
//! go to, and its own agents with the projects they are offered in.
//!
//! `scripts/build.sh` loads them from `desktop/organization/`, a folder git ignores, into the
//! environment of every command it runs (`organization.env` like a `.env` file; `agents/` through
//! `AI_BRIDGE_ORG_AGENTS`), and they are compiled in. A build without that folder carries none of
//! them, so the public source names no organization: a new profile has no endpoint, Jira and
//! Bitbucket have no address until the user types one, and a bug report says that the build has no
//! address to send it to.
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

/// Where every bug report goes (`AI_BRIDGE_ORG_BUG_REPORT_TO`); empty when the build has no address.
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
