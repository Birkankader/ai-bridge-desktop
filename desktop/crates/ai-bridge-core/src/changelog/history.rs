//! What a repository's history says about its releases: which commits are releases, and which
//! developments went into each.
//!
//! A release is a commit of its own that says so in its subject (`chore: version 1.4.0`,
//! `Release 1.4.0`), found by the words teams use or by the pattern the user gave. What belongs to
//! a release is what Git says is new in it: the commits reachable from its commit and not from an
//! earlier release's (`git log previous..release`).
//!
//! A development is a commit on the branch's first-parent line, so a merged pull request is one
//! and not its twenty commits. A pull merge (`Merge branch 'main' of …` on `main`) is nobody's
//! development: what it brought is walked in its place.

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// `git log --format=`: fields split by the unit separator, commits by the record separator.
pub const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%s%x1f%b%x1e";
/// The commits one look reads. Older releases than these reach are not listed.
pub const LOG_COMMITS: usize = 6000;
/// How deep a pull merge inside a pull merge is followed.
const MERGE_DEPTH: usize = 20;
const MAX_ISSUES: usize = 8;
/// The developments one release lists, the newest ones.
const MAX_DEVELOPMENTS: usize = 500;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub date: String,
    pub subject: String,
    pub body: String,
}

/// One development of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Development {
    pub commit: Commit,
    /// The subjects of the commits a merge brought.
    pub merged: Vec<String>,
    /// Jira issues its messages name, such as `PRJ-12`.
    pub issues: Vec<String>,
    /// It was taken back, or takes another back, within the same release: nothing of it is left.
    pub cancelled: bool,
}

/// One release and what went into it, newest development first. The one at the front has no commit:
/// it is what came after the last release.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Release {
    pub commit: Option<Commit>,
    pub version: Option<String>,
    pub developments: Vec<Development>,
    /// How many older ones are not listed.
    pub left_out: usize,
}

/// The key of what came after the last release.
pub const UNRELEASED: &str = "unreleased";

impl Release {
    pub fn key(&self) -> &str {
        self.commit
            .as_ref()
            .map_or(UNRELEASED, |commit| commit.id.as_str())
    }

    /// What the record of a sent page is kept under: the version, which a rebase does not change.
    pub fn sent_key(&self) -> &str {
        self.version.as_deref().unwrap_or(self.key())
    }
}

/// The output of `git log` with [`LOG_FORMAT`]. An entry that was cut short is left out.
pub fn parse(text: &str) -> Vec<Commit> {
    text.split('\u{1e}')
        .filter_map(|record| {
            let fields: Vec<&str> = record
                .trim_start_matches(['\r', '\n'])
                .splitn(7, '\u{1f}')
                .collect();
            let [id, parents, author, email, date, subject, body] = fields.as_slice() else {
                return None;
            };
            Some(Commit {
                id: (*id).to_owned(),
                parents: parents.split_whitespace().map(str::to_owned).collect(),
                author: (*author).to_owned(),
                email: (*email).to_owned(),
                date: (*date).to_owned(),
                subject: subject.trim().to_owned(),
                body: body.trim().to_owned(),
            })
        })
        .collect()
}

fn cached(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a valid pattern"))
}

const VERSION: &str = r"v?(\d+(?:\.\d+){1,3}(?:[-+.][0-9A-Za-z][0-9A-Za-z.+-]*)?)";

/// Whether a commit's subject says it is a release, and of which version when it names one.
/// `pattern` is how the project's release commits begin, `{version}` standing for the version;
/// without one the usual ways are known.
pub fn release_of(subject: &str, pattern: Option<&str>) -> Option<Option<String>> {
    let subject = subject.trim();
    let version = match pattern.map(str::trim).filter(|pattern| !pattern.is_empty()) {
        Some(pattern) => given_release(subject, pattern)?,
        None => Some(usual_release(subject)?),
    };
    // Maven's "next development version" is the opposite of a release.
    let next = version
        .as_deref()
        .is_some_and(|version| version.to_uppercase().ends_with("SNAPSHOT"));
    (!next).then_some(version)
}

fn given_release(subject: &str, pattern: &str) -> Option<Option<String>> {
    let parts: Vec<String> = pattern.split("{version}").map(regex::escape).collect();
    let named = parts.len() > 1;
    let source = format!("(?i)^{}", parts.join(VERSION));
    let found = Regex::new(&source).ok()?.captures(subject)?;
    Some(named.then(|| found[1].trim_end_matches('.').to_owned()))
}

/// `chore: version 1.4.0`, `chore(release): 1.4.0`, `Release v1.4.0 (#12)`, `Sürüm 1.4.0`, `1.4.0`,
/// `[maven-release-plugin] prepare release app-1.4.0`, `Merge branch 'release/1.4.0'`. A subject that
/// says anything else beside the version ("fix: read version 2.0.0 files") is no release.
fn usual_release(subject: &str) -> Option<String> {
    static MERGE: OnceLock<Regex> = OnceLock::new();
    static MAVEN: OnceLock<Regex> = OnceLock::new();
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    static NUMBER: OnceLock<Regex> = OnceLock::new();
    static PULL: OnceLock<Regex> = OnceLock::new();
    let merge = cached(
        &MERGE,
        &format!(r"(?i)^merge\b.*\b(?:release|hotfix|sürüm|surum)s?[/ _-]{VERSION}"),
    );
    if let Some(found) = merge.captures(subject) {
        return Some(found[1].trim_end_matches(['.', '-']).to_owned());
    }
    let maven = cached(
        &MAVEN,
        &format!(r"(?i)^\[maven-release-plugin\]\s*prepare release\s+(?:\S*?-)?{VERSION}$"),
    );
    if let Some(found) = maven.captures(subject) {
        return Some(found[1].to_owned());
    }
    // `type(scope): `. Another scope than the release itself is another package's version.
    let prefix = cached(&PREFIX, r"^[A-Za-z]+(?:\(([^)]*)\))?!?:\s*");
    let mut rest = subject;
    if let Some(found) = prefix.captures(subject) {
        if let Some(scope) = found.get(1) {
            if !is_release_word(&scope.as_str().to_lowercase()) {
                return None;
            }
        }
        rest = &subject[found[0].len()..];
    }
    let pull = cached(&PULL, r"\s*\((?:#|!|pull request #)\d+\)\s*$");
    let rest = pull.replace(rest, "");
    let number = cached(&NUMBER, &format!(r"(?:^|[\s:/_-]){VERSION}(?:$|[\s:,])"));
    let found = number.captures(&rest)?;
    let version = found[1].trim_end_matches('.').to_owned();
    let around = rest.replacen(&found[1], " ", 1).to_lowercase();
    let words: Vec<&str> = around
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let filler = [
        "to", "the", "a", "new", "for", "set", "prepare", "cut", "publish", "yeni", "için",
    ];
    let only_a_release = words
        .iter()
        .all(|word| is_release_word(word) || filler.contains(word));
    let says_so = words.is_empty() || words.iter().any(|word| is_release_word(word));
    (only_a_release && says_so).then_some(version)
}

fn is_release_word(word: &str) -> bool {
    matches!(
        word,
        "release"
            | "released"
            | "releases"
            | "releasing"
            | "version"
            | "versiyon"
            | "bump"
            | "tag"
            | "v"
            | "sürüm"
            | "surum"
            | "sürümü"
            | "surumu"
            | "yayın"
            | "yayin"
            | "yayını"
            | "yayini"
    )
}

/// The branch a pull merge brought into itself: `Merge branch 'main' of <url>`,
/// `Merge remote-tracking branch 'origin/main'` on `main`.
fn is_pull_merge(commit: &Commit, branch: &str) -> bool {
    static PULL: OnceLock<Regex> = OnceLock::new();
    if commit.parents.len() != 2 {
        return false;
    }
    let pull = cached(
        &PULL,
        r"^Merge (?:branch '([^']+)' of \S+|remote-tracking branch '[^'/]+/([^']+)')(?: into (\S+))?$",
    );
    let Some(found) = pull.captures(&commit.subject) else {
        return false;
    };
    let from = found
        .get(1)
        .or(found.get(2))
        .map_or("", |name| name.as_str());
    let into = found
        .get(3)
        .map_or(branch, |name| name.as_str().trim_matches('\''));
    from == branch && into == branch
}

struct Graph {
    commits: Vec<Commit>,
    at: HashMap<String, usize>,
}

impl Graph {
    fn index(&self, id: &str) -> Option<usize> {
        self.at.get(id).copied()
    }

    /// Everything reachable from `start` that `seen` does not hold yet, `seen` growing by it.
    fn reach(&self, start: usize, seen: &mut HashSet<usize>) -> Vec<usize> {
        let mut new = Vec::new();
        let mut open = vec![start];
        while let Some(at) = open.pop() {
            if !seen.insert(at) {
                continue;
            }
            new.push(at);
            open.extend(
                self.commits[at]
                    .parents
                    .iter()
                    .filter_map(|id| self.index(id)),
            );
        }
        new
    }

    /// The first-parent line from `head` until a commit in `stop`, pull merges replaced by what
    /// they brought. Newest first.
    fn line(
        &self,
        head: usize,
        stop: &HashSet<usize>,
        branch: &str,
        depth: usize,
        out: &mut Vec<usize>,
    ) {
        let mut next = Some(head);
        while let Some(at) = next.filter(|at| !stop.contains(at)) {
            let commit = &self.commits[at];
            let first = commit.parents.first().and_then(|id| self.index(id));
            let second = commit.parents.get(1).and_then(|id| self.index(id));
            match (first, second) {
                (Some(first), Some(second)) if depth > 0 && is_pull_merge(commit, branch) => {
                    let mut own = HashSet::new();
                    self.reach(first, &mut own);
                    self.line(second, &own, branch, depth - 1, out);
                }
                _ => out.push(at),
            }
            next = first;
        }
    }

    /// The subjects a merge brought, newest first.
    fn merged(&self, at: usize) -> Vec<usize> {
        let commit = &self.commits[at];
        if commit.parents.len() < 2 {
            return Vec::new();
        }
        let mut own = HashSet::new();
        if let Some(first) = self.index(&commit.parents[0]) {
            self.reach(first, &mut own);
        }
        let mut brought: Vec<usize> = commit.parents[1..]
            .iter()
            .filter_map(|id| self.index(id))
            .flat_map(|second| self.reach(second, &mut own))
            .collect();
        brought.sort_unstable();
        brought
    }
}

/// The releases of a branch, newest first, each with what went into it; the first entry is what
/// came after the last release. `commits` is the log from the branch's head, `keep` how many
/// releases are worked out.
pub fn releases(
    commits: Vec<Commit>,
    branch: &str,
    pattern: Option<&str>,
    keep: usize,
) -> Vec<Release> {
    // `origin/main` and `main` are the same branch to a pull merge.
    let branch = branch.strip_prefix("origin/").unwrap_or(branch);
    let at = commits
        .iter()
        .enumerate()
        .map(|(at, commit)| (commit.id.clone(), at))
        .collect();
    let graph = Graph { commits, at };
    let mut line = Vec::new();
    if !graph.commits.is_empty() {
        graph.line(0, &HashSet::new(), branch, MERGE_DEPTH, &mut line);
    }
    let mut releases = vec![Release::default()];
    let mut heads = Vec::new();
    for &at in &line {
        if let Some(version) = release_of(&graph.commits[at].subject, pattern) {
            heads.push(at);
            releases.push(Release {
                commit: Some(graph.commits[at].clone()),
                version,
                ..Release::default()
            });
        }
    }
    // Oldest first: a commit belongs to the first release it is in.
    let mut seen = HashSet::new();
    let mut belongs: HashMap<usize, usize> = HashMap::new();
    for (release, &head) in heads.iter().enumerate().rev() {
        for at in graph.reach(head, &mut seen) {
            belongs.insert(at, release + 1);
        }
    }
    releases.truncate(keep + 1);
    for &at in &line {
        let release = belongs.get(&at).copied().unwrap_or(0);
        if heads.contains(&at) || release >= releases.len() {
            continue;
        }
        let release = &mut releases[release];
        if release.developments.len() == MAX_DEVELOPMENTS {
            release.left_out += 1;
            continue;
        }
        release.developments.push(development(&graph, at));
    }
    for release in &mut releases {
        cancel_reverts(&mut release.developments);
    }
    releases
}

fn development(graph: &Graph, at: usize) -> Development {
    let commit = graph.commits[at].clone();
    let brought = graph.merged(at);
    let mut words = format!("{}\n{}", commit.subject, commit.body);
    for &other in &brought {
        words.push('\n');
        words.push_str(&graph.commits[other].subject);
    }
    Development {
        issues: issue_keys(&words),
        merged: brought
            .into_iter()
            .map(|other| graph.commits[other].subject.clone())
            .collect(),
        cancelled: false,
        commit,
    }
}

/// Jira keys in the order they appear. What only looks like one (`UTF-8`, `SHA-256`) is left out.
pub fn issue_keys(text: &str) -> Vec<String> {
    static KEY: OnceLock<Regex> = OnceLock::new();
    let key = cached(&KEY, r"\b([A-Z][A-Z0-9]{1,9})-([1-9]\d{0,6})\b");
    let not_a_project = [
        "UTF", "SHA", "ISO", "RFC", "CVE", "CWE", "GPT", "HTTP", "TLS", "SSL", "IEEE", "ES", "AES",
        "RSA", "MD", "EC", "PEP", "JSR", "WCAG", "X", "H",
    ];
    let mut keys: Vec<String> = Vec::new();
    for found in key.captures_iter(text) {
        let whole = found[0].to_owned();
        if !not_a_project.contains(&&found[1]) && !keys.contains(&whole) {
            keys.push(whole);
        }
        if keys.len() == MAX_ISSUES {
            break;
        }
    }
    keys
}

/// `git revert` names what it takes back. Both sides within one release leave nothing to tell;
/// taking back what an earlier release brought is a change like any other. Newest first, so a
/// revert that was itself taken back cancels with that one and the first change stays.
fn cancel_reverts(developments: &mut [Development]) {
    static REVERTS: OnceLock<Regex> = OnceLock::new();
    let reverts = cached(&REVERTS, r"This reverts commit ([0-9a-f]{7,40})");
    for at in 0..developments.len() {
        if developments[at].cancelled {
            continue;
        }
        let Some(target) = reverts
            .captures(&developments[at].commit.body)
            .map(|found| found[1].to_owned())
        else {
            continue;
        };
        let other = developments
            .iter()
            .skip(at + 1)
            .position(|other| !other.cancelled && other.commit.id.starts_with(&target));
        if let Some(offset) = other {
            developments[at].cancelled = true;
            developments[at + 1 + offset].cancelled = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, parents: &[&str], subject: &str) -> Commit {
        Commit {
            id: id.into(),
            parents: parents.iter().map(|id| (*id).to_owned()).collect(),
            subject: subject.into(),
            ..Commit::default()
        }
    }

    fn ids(release: &Release) -> Vec<&str> {
        release
            .developments
            .iter()
            .map(|each| each.commit.id.as_str())
            .collect()
    }

    #[test]
    fn a_release_commit_is_known_by_the_words_teams_use() {
        for (subject, version) in [
            ("chore: version 0.102.1", "0.102.1"),
            ("chore(release): 1.4.0", "1.4.0"),
            ("Release v1.4.0 (#12)", "1.4.0"),
            ("release: bump version to 2.0.0-rc.1", "2.0.0-rc.1"),
            ("v3.1", "3.1"),
            ("1.4.0", "1.4.0"),
            ("Sürüm 1.4.0", "1.4.0"),
            ("Yeni sürüm: 1.4.0", "1.4.0"),
            (
                "[maven-release-plugin] prepare release desk-app-7.2.0",
                "7.2.0",
            ),
            ("Merge branch 'release/1.4.0' into develop", "1.4.0"),
            ("Merge pull request #7 from acme/release-1.4.0", "1.4.0"),
        ] {
            assert_eq!(
                release_of(subject, None),
                Some(Some(version.into())),
                "{subject}"
            );
        }
        for subject in [
            "fix: read version 2.0.0 files",
            "chore(deps): bump serde to 1.2.3",
            "chore(office-server): version 0.9.0",
            "chore(release): the app's releases link to their source",
            "Bump version to 1.5.0-SNAPSHOT",
            "[maven-release-plugin] prepare for next development iteration",
            "feat: 3.5 times faster",
        ] {
            assert_eq!(release_of(subject, None), None, "{subject}");
        }
    }

    #[test]
    fn the_users_own_words_for_a_release_replace_the_usual_ones() {
        let own = Some("Deploy {version} to production");
        assert_eq!(
            release_of("deploy 24.12.1 to production now", own),
            Some(Some("24.12.1".into()))
        );
        assert_eq!(release_of("chore: version 1.0.0", own), None);
        // A release without a number, and characters a pattern language would read as its own.
        assert_eq!(release_of("[REL] Kasım", Some("[REL]")), Some(None));
        assert_eq!(
            release_of("chore: version 1.0.0", Some("  ")),
            Some(Some("1.0.0".into()))
        );
    }

    #[test]
    fn each_release_holds_what_came_since_the_one_before() {
        let log = vec![
            commit("g", &["f"], "feat: later"),
            commit("f", &["e"], "chore: version 1.1.0"),
            commit("e", &["d"], "fix: two"),
            commit("d", &["c"], "feat: one"),
            commit("c", &["b"], "chore: version 1.0.0"),
            commit("b", &["a"], "feat: first"),
            commit("a", &[], "init"),
        ];
        let found = releases(log.clone(), "main", None, 10);
        let versions: Vec<_> = found.iter().map(|each| each.version.as_deref()).collect();
        assert_eq!(versions, [None, Some("1.1.0"), Some("1.0.0")]);
        assert_eq!(ids(&found[0]), ["g"]);
        assert_eq!(ids(&found[1]), ["e", "d"]);
        assert_eq!(ids(&found[2]), ["b", "a"]);
        assert_eq!(
            (found[0].key(), found[1].key(), found[1].sent_key()),
            (UNRELEASED, "f", "1.1.0")
        );
        assert_eq!(releases(log, "main", None, 1).len(), 2);
        assert_eq!(
            releases(Vec::new(), "main", None, 5),
            vec![Release::default()]
        );
    }

    #[test]
    fn a_merged_branch_is_one_development_and_a_pull_is_none() {
        let log = vec![
            // Somebody pulled: what came with it (a release and a merged branch) is on `main` too.
            commit(
                "p",
                &["l", "r"],
                "Merge branch 'main' of https://git.example.com/app",
            ),
            commit("r", &["m"], "chore: version 2.0.0"),
            commit(
                "m",
                &["o", "w2"],
                "Merge pull request #4 from acme/feature/PRJ-12-login",
            ),
            commit("w2", &["w1"], "wip"),
            commit("w1", &["o"], "PRJ-13 login form"),
            commit("l", &["o"], "fix: made before the pull"),
            commit("o", &[], "chore: version 1.0.0"),
        ];
        let found = releases(log, "origin/main", None, 10);
        // Made before the pull and still in no release: reachability says so, not the order.
        assert_eq!(ids(&found[0]), ["l"]);
        assert_eq!(ids(&found[1]), ["m"]);
        let merge = &found[1].developments[0];
        assert_eq!(merge.merged, ["wip", "PRJ-13 login form"]);
        assert_eq!(merge.issues, ["PRJ-12", "PRJ-13"]);
    }

    #[test]
    fn what_was_taken_back_before_the_release_cancels_out() {
        let mut undo = commit("cccccccc", &["bbbbbbbb"], "Revert \"feat: one\"");
        undo.body = "This reverts commit aaaaaaaa.".into();
        let mut again = commit("dddddddd", &["cccccccc"], "Reapply \"feat: one\"");
        again.body = "This reverts commit cccccccc.".into();
        let base = [
            commit("bbbbbbbb", &["aaaaaaaa"], "fix: two"),
            commit("aaaaaaaa", &["00000000"], "feat: one"),
            commit("00000000", &[], "chore: version 1.0.0"),
        ];
        let left = |log: Vec<Commit>| -> Vec<String> {
            releases(log, "main", None, 5)[0]
                .developments
                .iter()
                .filter(|each| !each.cancelled)
                .map(|each| each.commit.id.clone())
                .collect()
        };
        let mut log = vec![undo.clone()];
        log.extend(base.clone());
        assert_eq!(left(log), ["bbbbbbbb"]);
        let mut log = vec![again, undo.clone()];
        log.extend(base.clone());
        assert_eq!(left(log), ["bbbbbbbb", "aaaaaaaa"]);
        // Taking back what an earlier release brought is a change to tell.
        undo.body = "This reverts commit 99999999.".into();
        let mut log = vec![undo];
        log.extend(base);
        assert_eq!(left(log).len(), 3);
    }

    #[test]
    fn the_log_is_read_field_by_field() {
        let text = "a1\u{1f}b1 b2\u{1f}Ada\u{1f}ada@example.com\u{1f}2026-12-28T10:00:00+03:00\u{1f}feat: x\u{1f}two\nlines\n\u{1e}\nb1\u{1f}\u{1f}Ada\u{1f}a\u{1f}d\u{1f}s\u{1f}\u{1e}\nc1\u{1f}cut";
        let commits = parse(text);
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].parents, ["b1", "b2"]);
        assert_eq!(commits[0].body, "two\nlines");
        assert!(commits[1].parents.is_empty());
        assert_eq!(
            issue_keys("UTF-8 PRJ-1, prj-2 PRJ-1 AB2-30"),
            ["PRJ-1", "AB2-30"]
        );
    }
}
