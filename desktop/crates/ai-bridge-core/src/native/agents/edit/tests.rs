use super::super::MAX_CHOICES;
use super::*;
use crate::native::mcp::config::ConfigStore;
use crate::native::plugins::Plugins;
use crate::native::task_plan::Rules;
use crate::Paths;

struct Rig {
    home: tempfile::TempDir,
    agents: Agents,
    teams: Teams,
}

fn rig() -> Rig {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path());
    Rig {
        agents: Agents::new(&paths),
        teams: Teams::new(&paths),
        home,
    }
}

impl Rig {
    fn data_dir(&self) -> PathBuf {
        Paths::new(self.home.path()).data_dir()
    }
    fn path(&self, name: &str) -> PathBuf {
        self.data_dir().join("agents").join(format!("{name}.md"))
    }
    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }
    fn put(&self, name: &str, text: &str) {
        std::fs::create_dir_all(self.data_dir().join("agents")).unwrap();
        std::fs::write(self.path(name), text).unwrap();
    }
    fn sha(&self, name: &str) -> String {
        frontmatter::digest(&std::fs::read(self.path(name)).unwrap())
    }
    /// The file names in the agents folder, temporary files included.
    fn folder(&self) -> Vec<String> {
        let mut names = std::fs::read_dir(self.data_dir().join("agents"))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
    /// An installed and enabled plugin `sample` with the agent `sample-review` and the skill
    /// `sample-tidy`.
    fn plugin(&self) {
        let source = self.home.path().join("downloads").join("sample");
        for (relative, text) in [
            (
                "plugin.json",
                r#"{"name":"sample","version":"1.0.0","description":"One of each"}"#,
            ),
            (
                "agents/review.md",
                "---\ndescription: Reviews\nread_only: true\n---\nReview the code.",
            ),
            (
                "skills/tidy/SKILL.md",
                "---\nname: tidy\ndescription: Tidies\n---\nTidy the code.",
            ),
        ] {
            let path = source.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let paths = Paths::new(self.home.path());
        let plugins = Plugins::at(&paths.data_dir()).without_bundled();
        let servers = ConfigStore::new(&paths);
        plugins.install(&source, &servers).unwrap();
        let sha256 = plugins.view(&servers)["plugins"][0]["sha256"]
            .as_str()
            .unwrap()
            .to_owned();
        plugins
            .set_enabled("sample", true, Some(&sha256), &servers)
            .unwrap();
    }
}

fn form(payload: Value) -> Content {
    content(&payload).unwrap()
}

fn row<'a>(list: &'a Value, name: &str) -> &'a Value {
    list["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("{name} is not listed"))
}

fn rules() -> Rules {
    Rules {
        agents: vec![("postgis".into(), false), ("crs-reviewer".into(), true)],
        locked: vec![],
        parallel: 3,
        plan_mode: false,
    }
}

const SQL: &str = "---\r\nname: sql\r\n# my note\r\ndescription: Old\r\nmodel: opus\r\ntools:\r\n  - read_file\r\n  - search_files\r\ncolor: purple\r\nunknown: [1, 2]\r\n---\r\nOld body.\r\n";

#[test]
fn the_form_makes_a_file_the_loader_reads_back_as_the_form() {
    let rig = rig();
    let saved = rig
        .agents
        .create(
            "sql-review",
            form(json!({
                "description": "Reviews SQL: indexes and plans",
                "instructions": "  Check the plan.\r\n\r\nThen the index.\n",
                "tools": ["read_file", "search_files", "read_file"],
                "readOnly": true,
                "color": "blue",
                "icon": "database",
            })),
            &rig.teams,
        )
        .unwrap();
    // `: ` would end a key in plain YAML, so the description is quoted; a new file has `\n`.
    assert_eq!(
        rig.file("sql-review"),
        "---\ndescription: 'Reviews SQL: indexes and plans'\ntools: [read_file, search_files]\nread_only: true\ncolor: blue\nicon: database\n---\n\nCheck the plan.\n\nThen the index.\n"
    );
    let agent = &saved["agent"];
    assert_eq!(agent["name"], "sql-review");
    assert_eq!(agent["description"], "Reviews SQL: indexes and plans");
    assert_eq!(agent["instructions"], "Check the plan.\n\nThen the index.");
    assert_eq!(agent["tools"], json!(["read_file", "search_files"]));
    assert_eq!(agent["readOnly"], true);
    assert_eq!(
        (agent["color"].as_str(), agent["icon"].as_str()),
        (Some("blue"), Some("database"))
    );
    assert_eq!(agent["source"], "user");
    assert_eq!(agent["editable"], true);
    assert_eq!(agent["enabled"], true);
    assert_eq!(agent["sha256"], rig.sha("sql-review"));
    assert_eq!(agent["text"], rig.file("sql-review"));
    assert_eq!(agent["teams"], json!([]));
    assert_eq!(saved["replaces"], Value::Null);
    let listed = row(&saved["agents"], "sql-review");
    assert_eq!(listed["source"], "user");
    assert_eq!(listed["color"], "blue");
    assert_eq!(listed["overBudget"], false);
    // No tools means the tools a child already has: the key is not written at all.
    let plain = rig
        .agents
        .create(
            "plain",
            form(json!({"description":"Plain","instructions":"Do it."})),
            &rig.teams,
        )
        .unwrap();
    assert_eq!(
        rig.file("plain"),
        "---\ndescription: Plain\n---\n\nDo it.\n"
    );
    assert_eq!(plain["agent"]["tools"], Value::Null);
    assert_eq!(plain["agent"]["readOnly"], false);
}

#[test]
fn a_save_changes_only_its_own_keys_and_keeps_the_rest_of_the_file() {
    let rig = rig();
    rig.put("sql", SQL);
    let fields = json!({"description":"New","instructions":"Old body.","tools":["read_file"],"readOnly":false,"color":"purple","icon":"map"});
    let saved = rig
        .agents
        .update(
            "sql",
            None,
            &rig.sha("sql"),
            form(fields.clone()),
            &rig.teams,
        )
        .unwrap();
    assert_eq!(
        rig.file("sql"),
        "---\r\nname: sql\r\n# my note\r\ndescription: New\r\nmodel: opus\r\ntools: [read_file]\r\ncolor: purple\r\nunknown: [1, 2]\r\nicon: map\r\n---\r\nOld body.\r\n"
    );
    assert_eq!(saved["teams"], json!([]));
    assert!(saved.get("renamed").is_none());
    assert_eq!(saved["agent"]["sha256"], rig.sha("sql"));

    // The same fields again write the same bytes.
    let before = rig.file("sql");
    rig.agents
        .update("sql", None, &rig.sha("sql"), form(fields), &rig.teams)
        .unwrap();
    assert_eq!(rig.file("sql"), before);

    // New instructions keep the file's own line ends, and the same text again moves nothing.
    let lines = json!({"description":"New","instructions":"Line one\nLine two","tools":["read_file"],"color":"purple","icon":"map"});
    rig.agents
        .update(
            "sql",
            None,
            &rig.sha("sql"),
            form(lines.clone()),
            &rig.teams,
        )
        .unwrap();
    assert!(
        rig.file("sql")
            .ends_with("icon: map\r\n---\r\n\r\nLine one\r\nLine two\r\n"),
        "{}",
        rig.file("sql")
    );
    assert!(!rig.file("sql").replace("\r\n", "").contains('\n'));
    let before = rig.file("sql");
    rig.agents
        .update("sql", None, &rig.sha("sql"), form(lines), &rig.teams)
        .unwrap();
    assert_eq!(rig.file("sql"), before);
    assert_eq!(rig.folder(), ["sql.md"]);
}

#[test]
fn the_form_sets_changes_and_clears_an_agents_model_and_a_save_that_does_not_say_keeps_it() {
    let rig = rig();
    let saved = rig
        .agents
        .create(
            "reader",
            form(json!({"description":"Reads documents","instructions":"Read it.","model":" org/reader:latest "})),
            &rig.teams,
        )
        .unwrap();
    // A colon inside an ID does not end a key in YAML, so it is written plain.
    assert_eq!(
        rig.file("reader"),
        "---\ndescription: Reads documents\nmodel: org/reader:latest\n---\n\nRead it.\n"
    );
    assert_eq!(saved["agent"]["model"], "org/reader:latest");
    assert_eq!(
        row(&saved["agents"], "reader")["model"],
        "org/reader:latest"
    );

    // The same model again moves nothing; another one changes the line where it stands.
    rig.put("sql", SQL);
    let keep = json!({"description":"Old","instructions":"Old body.","tools":["read_file","search_files"],"color":"purple","model":"opus"});
    rig.agents
        .update("sql", None, &rig.sha("sql"), form(keep), &rig.teams)
        .unwrap();
    assert_eq!(rig.file("sql"), SQL);
    let change = json!({"description":"Old","instructions":"Old body.","tools":["read_file","search_files"],"color":"purple","model":"GLM-5.3-Flash"});
    let saved = rig
        .agents
        .update("sql", None, &rig.sha("sql"), form(change), &rig.teams)
        .unwrap();
    assert_eq!(
        rig.file("sql"),
        SQL.replace("model: opus", "model: GLM-5.3-Flash")
    );
    assert_eq!(saved["agent"]["model"], "GLM-5.3-Flash");

    // A save that does not name the key (a page from an older release) keeps the line.
    let silent = json!({"description":"Old","instructions":"Old body.","tools":["read_file","search_files"],"color":"purple"});
    rig.agents
        .update("sql", None, &rig.sha("sql"), form(silent), &rig.teams)
        .unwrap();
    assert!(rig.file("sql").contains("model: GLM-5.3-Flash\r\n"));

    // "The chat's own model" takes the line out, and the rest of the file stays.
    let clear = json!({"description":"Old","instructions":"Old body.","tools":["read_file","search_files"],"color":"purple","model":null});
    let saved = rig
        .agents
        .update(
            "sql",
            None,
            &rig.sha("sql"),
            form(clear.clone()),
            &rig.teams,
        )
        .unwrap();
    assert_eq!(rig.file("sql"), SQL.replace("model: opus\r\n", ""));
    assert_eq!(saved["agent"]["model"], Value::Null);

    // Claude Code's `inherit` already means that, so its line is left alone.
    rig.put("sql", &SQL.replace("model: opus", "model: inherit"));
    rig.agents
        .update("sql", None, &rig.sha("sql"), form(clear), &rig.teams)
        .unwrap();
    assert!(rig.file("sql").contains("model: inherit\r\n"));

    // A model that cannot be one line, or is too long, is refused under its field.
    for model in [json!("two\nlines"), json!("m".repeat(257)), json!(7)] {
        let error =
            content(&json!({"description":"d","instructions":"b","model":model})).unwrap_err();
        assert!(error.starts_with("[field model] "), "{error}");
    }
}

#[test]
fn a_colour_the_app_does_not_know_is_ignored_and_its_line_kept_until_the_user_picks_one() {
    let agent = parse(
        "a",
        "---\ndescription: d\ncolor: teal\nicon: Globe\n---\nbody",
    )
    .unwrap();
    assert_eq!(agent.color, None);
    assert_eq!(agent.icon.as_deref(), Some("globe"));
    let mut colours = HashSet::new();
    let mut marks = HashSet::new();
    for (name, text) in super::super::BUNDLED {
        let agent = parse(name, text).unwrap();
        assert!(agent.color.is_some() && agent.icon.is_some(), "{name}");
        // Three sets, each shown together: Acme-J, GIS, and everyday development.
        let set = if name.starts_with("acme-j-") {
            "acme-j"
        } else if ["gis-", "postgis-", "qgis-"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            "gis"
        } else {
            "development"
        };
        assert!(
            colours.insert((set, agent.color.clone())),
            "{name} shares a colour with another agent in its set"
        );
        assert!(
            marks.insert((agent.color, agent.icon)),
            "{name} shares a mark"
        );
    }

    let rig = rig();
    rig.put("look", "---\ndescription: d\ncolor: teal\n---\nbody\n");
    let detail = rig.agents.detail("look", &rig.teams).unwrap();
    assert_eq!(detail["color"], Value::Null);
    assert_eq!(detail["problem"], Value::Null);
    assert_eq!(row(&rig.agents.list(), "look")["color"], Value::Null);
    rig.agents
        .update(
            "look",
            None,
            &rig.sha("look"),
            form(json!({"description":"changed","instructions":"body"})),
            &rig.teams,
        )
        .unwrap();
    assert_eq!(
        rig.file("look"),
        "---\ndescription: changed\ncolor: teal\n---\nbody\n"
    );
    rig.agents
        .update(
            "look",
            None,
            &rig.sha("look"),
            form(json!({"description":"changed","instructions":"body","color":"red"})),
            &rig.teams,
        )
        .unwrap();
    assert_eq!(
        rig.file("look"),
        "---\ndescription: changed\ncolor: red\n---\nbody\n"
    );
    // The form itself names only what the app knows.
    assert!(
        content(&json!({"description":"d","instructions":"b","color":"teal"}))
            .unwrap_err()
            .starts_with("[field color] ")
    );
    assert!(
        content(&json!({"description":"d","instructions":"b","icon":"unicorn"}))
            .unwrap_err()
            .starts_with("[field icon] ")
    );
}

#[test]
fn a_save_that_would_not_load_or_read_back_is_refused_and_writes_nothing() {
    let refused = |payload: Value, field: &str| {
        let error = content(&payload).unwrap_err();
        assert!(error.starts_with(&format!("[field {field}] ")), "{error}");
    };
    refused(
        json!({"description":"Says \"hi\"","instructions":"x"}),
        "description",
    );
    refused(
        json!({"description":"two\nlines","instructions":"x"}),
        "description",
    );
    refused(
        json!({"description":"d".repeat(1025),"instructions":"x"}),
        "description",
    );
    refused(json!({"description":"","instructions":"x"}), "description");
    refused(
        json!({"description":"d","instructions":" \n "}),
        "instructions",
    );
    refused(
        json!({"description":"d","instructions":"x","tools":["read file"]}),
        "tools",
    );
    refused(
        json!({"description":"d","instructions":"x","tools":"read_file"}),
        "tools",
    );
    refused(
        json!({"description":"d","instructions":"x","readOnly":"yes"}),
        "readOnly",
    );

    let rig = rig();
    // No quoting reads back as this text in every reader.
    let error = rig
        .agents
        .create(
            "both",
            form(json!({"description":"it's \"both\": x","instructions":"x"})),
            &rig.teams,
        )
        .unwrap_err();
    assert!(error.starts_with("[field description] "), "{error}");
    let raw = |text: &str| {
        rig.agents
            .create("raw", Content::Raw(text.into()), &rig.teams)
    };
    for (text, reason) in [
        ("no frontmatter", "it must start with a --- line"),
        ("---\ndescription: d\nbody", "no closing --- line"),
        (
            "---\nread_only: maybe\ndescription: d\n---\nbody",
            "read_only must be true or false",
        ),
        ("---\nname: x\n---\nbody", "it needs a description"),
        ("---\ndescription: d\n---\n  \n", "it needs instructions"),
        (
            "---\ndescription: d\ntools: [no way]\n---\nbody",
            "each tool name",
        ),
    ] {
        let error = raw(text).unwrap_err();
        assert!(error.starts_with("The file would not load: "), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    let large = format!("---\ndescription: d\n---\n{}", "x".repeat(MAX_AGENT_FILE));
    assert!(raw(&large)
        .unwrap_err()
        .starts_with("[field instructions] An agent file can be at most 32 KiB"));
    assert!(rig
        .agents
        .create(
            "bad name",
            form(json!({"description":"d","instructions":"x"})),
            &rig.teams
        )
        .unwrap_err()
        .starts_with("[field name] "));
    assert!(rig.folder().is_empty());

    // An update that would not load leaves the file as it was.
    rig.put("kept", "---\ndescription: d\n---\nbody\n");
    let error = rig
        .agents
        .update(
            "kept",
            None,
            &rig.sha("kept"),
            Content::Raw("---\ndescription: d\n---\n".into()),
            &rig.teams,
        )
        .unwrap_err();
    assert!(error.contains("it needs instructions"), "{error}");
    assert_eq!(rig.file("kept"), "---\ndescription: d\n---\nbody\n");
    // Text mode fixes a broken file.
    rig.put("broken", "---\ndescription: d\n");
    let detail = rig.agents.detail("broken", &rig.teams).unwrap();
    assert_eq!(detail["problem"], "frontmatter");
    assert_eq!(detail["text"], "---\ndescription: d\n");
    rig.agents
        .update(
            "broken",
            None,
            detail["sha256"].as_str().unwrap(),
            Content::Raw("---\ndescription: d\n---\nfixed\n".into()),
            &rig.teams,
        )
        .unwrap();
    assert_eq!(
        rig.agents.detail("broken", &rig.teams).unwrap()["problem"],
        Value::Null
    );
    assert_eq!(rig.folder(), ["broken.md", "kept.md"]);
}

#[test]
fn a_file_changed_outside_the_app_is_not_overwritten_or_deleted() {
    let rig = rig();
    rig.put("sql", SQL);
    let loaded = rig.sha("sql");
    rig.put("sql", "---\ndescription: theirs\n---\nTheir body.\n");
    let error = rig
        .agents
        .update(
            "sql",
            None,
            &loaded,
            form(json!({"description":"mine","instructions":"Mine."})),
            &rig.teams,
        )
        .unwrap_err();
    assert_eq!(error, frontmatter::stale("agent's file"));
    let error = rig
        .agents
        .delete("sql", Some(&loaded), &rig.teams)
        .unwrap_err();
    assert_eq!(error, frontmatter::stale("agent's file"));
    assert_eq!(
        rig.file("sql"),
        "---\ndescription: theirs\n---\nTheir body.\n"
    );
    // With the digest of the bytes now on disk the delete goes ahead.
    rig.agents
        .delete("sql", Some(&rig.sha("sql")), &rig.teams)
        .unwrap();
    assert!(rig.folder().is_empty());
}

#[test]
fn renaming_renames_it_in_the_team_templates_and_keeps_it_off() {
    let rig = rig();
    let fields = json!({"description":"Writes SQL","instructions":"Index it."});
    rig.agents
        .create("postgis", form(fields.clone()), &rig.teams)
        .unwrap();
    rig.agents
        .create("other", form(fields.clone()), &rig.teams)
        .unwrap();
    let team = rig
        .teams
        .save(
            &json!({"name":"GIS","agents":["postgis","crs-reviewer"],"plan":{"goal":"Map","steps":[{"id":"a","title":"Index","agent":"postgis","prompt":"Index it"}]}}),
            &rules(),
        )
        .unwrap();
    let team_id = team["template"]["id"].clone();
    rig.agents.set_enabled("postgis", false).unwrap();
    let detail = rig.agents.detail("postgis", &rig.teams).unwrap();
    assert_eq!(detail["teams"], json!([{"id":team_id,"name":"GIS"}]));

    let saved = rig
        .agents
        .update(
            "postgis",
            Some("spatial-sql"),
            &rig.sha("postgis"),
            form(fields.clone()),
            &rig.teams,
        )
        .unwrap();
    assert_eq!(
        saved["renamed"],
        json!({"from":"postgis","to":"spatial-sql"})
    );
    assert_eq!(saved["teams"], json!([{"id":team_id,"name":"GIS"}]));
    assert_eq!(saved["agent"]["name"], "spatial-sql");
    assert_eq!(saved["agent"]["enabled"], false);
    assert_eq!(
        saved["agent"]["teams"],
        json!([{"id":team_id,"name":"GIS"}])
    );
    assert_eq!(rig.folder(), ["other.md", "spatial-sql.md"]);
    let view = rig.teams.view();
    assert_eq!(
        view["templates"][0]["agents"],
        json!(["spatial-sql", "crs-reviewer"])
    );
    assert_eq!(
        view["templates"][0]["plan"]["steps"][0]["agent"],
        "spatial-sql"
    );
    assert_eq!(
        rig.agents.detail("postgis", &rig.teams).unwrap_err(),
        "Unknown agent"
    );

    // A name the user already has is refused, in any case, and nothing moves.
    for taken in ["other", "OTHER"] {
        let error = rig
            .agents
            .update(
                "spatial-sql",
                Some(taken),
                &rig.sha("spatial-sql"),
                form(fields.clone()),
                &rig.teams,
            )
            .unwrap_err();
        assert!(
            error.starts_with("[field name] You already have an agent named"),
            "{error}"
        );
    }
    assert_eq!(rig.folder(), ["other.md", "spatial-sql.md"]);
    // A rename that only changes case renames the file.
    rig.agents
        .update(
            "other",
            Some("Other"),
            &rig.sha("other"),
            form(fields),
            &rig.teams,
        )
        .unwrap();
    assert_eq!(rig.folder(), ["Other.md", "spatial-sql.md"]);
}

/// Makes a write of `file` fail while it lives: on Windows the file is held open so that it cannot
/// be replaced; elsewhere its folder is read-only. `None` where that does not stop a write (root).
struct Hold {
    #[cfg(windows)]
    _file: std::fs::File,
    #[cfg(unix)]
    dir: PathBuf,
}

#[cfg(windows)]
fn hold(file: &Path) -> Option<Hold> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(file)
        .ok()?;
    Some(Hold { _file: file })
}

#[cfg(unix)]
fn hold(file: &Path) -> Option<Hold> {
    use std::os::unix::fs::PermissionsExt;
    let dir = file.parent()?.to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).ok()?;
    let hold = Hold { dir };
    let probe = hold.dir.join("probe");
    if std::fs::write(&probe, b"").is_ok() {
        let _ = std::fs::remove_file(&probe);
        return None;
    }
    Some(hold)
}

#[cfg(unix)]
impl Drop for Hold {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o755));
    }
}

#[test]
fn a_rename_that_cannot_finish_leaves_nothing_behind() {
    let rig = rig();
    let fields = json!({"description":"Writes SQL","instructions":"Index it."});
    rig.agents
        .create("postgis", form(fields.clone()), &rig.teams)
        .unwrap();
    rig.teams
        .save(&json!({"name":"GIS","agents":["postgis"]}), &rules())
        .unwrap();
    rig.agents.set_enabled("postgis", false).unwrap();
    let teams_file = rig.data_dir().join("native-team-templates.json");
    let choice_file = rig.data_dir().join("native-agents.json");
    let read = |path: &Path| std::fs::read(path).unwrap();
    let (agent, teams, choice) = (rig.file("postgis"), read(&teams_file), read(&choice_file));
    let data_dir_before = std::fs::read_dir(rig.data_dir()).unwrap().count();
    // The team templates cannot be written, then (on Windows) the on/off choice cannot: the second
    // undoes the templates it had already renamed.
    for held in [&teams_file, &choice_file] {
        let result = {
            let Some(_hold) = hold(held) else {
                return;
            };
            rig.agents.update(
                "postgis",
                Some("spatial-sql"),
                &rig.sha("postgis"),
                form(fields.clone()),
                &rig.teams,
            )
        };
        let error = result.unwrap_err();
        assert!(
            error.starts_with("The agent could not be renamed ("),
            "{error}"
        );
        assert!(error.ends_with("nothing changed."), "{error}");
        assert_eq!(rig.folder(), ["postgis.md"]);
        assert_eq!(rig.file("postgis"), agent);
        assert_eq!(read(&teams_file), teams);
        assert_eq!(read(&choice_file), choice);
        assert_eq!(
            std::fs::read_dir(rig.data_dir()).unwrap().count(),
            data_dir_before
        );
    }
}

#[test]
fn customizing_an_app_agent_replaces_it_and_deleting_the_copy_brings_it_back() {
    let rig = rig();
    let name = "postgis-specialist";
    let app = rig.agents.detail(name, &rig.teams).unwrap();
    assert_eq!(app["source"], "app");
    assert_eq!(app["editable"], false);
    assert_eq!(app["path"], Value::Null);
    assert_eq!(
        (app["color"].as_str(), app["icon"].as_str()),
        (Some("blue"), Some("database"))
    );
    let text = app["text"].as_str().unwrap().to_owned();
    assert_eq!(app["sha256"], frontmatter::digest(text.as_bytes()));

    // The app's agent itself cannot be changed or deleted.
    let error = rig
        .agents
        .update(
            name,
            None,
            app["sha256"].as_str().unwrap(),
            Content::Raw(text.clone()),
            &rig.teams,
        )
        .unwrap_err();
    assert!(error.contains("comes with the app"), "{error}");
    let error = rig.agents.delete(name, None, &rig.teams).unwrap_err();
    assert!(error.starts_with("Only your own agents"), "{error}");
    assert!(rig.folder().is_empty());

    // Customize: a file of the user's under the same name, which replaces the app's.
    let saved = rig
        .agents
        .create(name, Content::Raw(text.clone()), &rig.teams)
        .unwrap();
    assert_eq!(saved["replaces"], json!({"source":"app"}));
    assert_eq!(saved["agent"]["source"], "user");
    assert_eq!(saved["agent"]["replaces"], json!({"source":"app"}));
    assert_eq!(rig.file(name), text);
    let rows = saved["agents"]["agents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["name"] == name)
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["source"], "user");
    let error = rig
        .agents
        .create(name, Content::Raw(text), &rig.teams)
        .unwrap_err();
    assert!(
        error.starts_with("[field name] You already have"),
        "{error}"
    );

    // Restore: deleting the copy brings the app's back.
    let deleted = rig
        .agents
        .delete(name, Some(&rig.sha(name)), &rig.teams)
        .unwrap();
    assert_eq!(deleted["restored"], json!({"source":"app"}));
    assert_eq!(row(&deleted["agents"], name)["source"], "app");
    assert_eq!(
        rig.agents.detail(name, &rig.teams).unwrap()["source"],
        "app"
    );
    assert_eq!(
        rig.agents.delete("nobody", None, &rig.teams).unwrap_err(),
        "Unknown agent"
    );
}

#[test]
fn a_plugins_agent_is_read_only_and_a_copy_of_the_users_replaces_it() {
    let rig = rig();
    rig.plugin();
    let detail = rig.agents.detail("sample-review", &rig.teams).unwrap();
    assert_eq!(detail["source"], "plugin");
    assert_eq!(detail["plugin"], "sample");
    assert_eq!(detail["editable"], false);
    assert_eq!(detail["readOnly"], true);
    let text = detail["text"].as_str().unwrap().to_owned();
    assert!(text.contains("Review the code."));
    assert_eq!(row(&rig.agents.list(), "sample-review")["plugin"], "sample");
    let error = rig
        .agents
        .update(
            "sample-review",
            None,
            detail["sha256"].as_str().unwrap(),
            Content::Raw(text.clone()),
            &rig.teams,
        )
        .unwrap_err();
    assert!(error.contains("comes from the plugin sample"), "{error}");
    let error = rig
        .agents
        .delete("sample-review", None, &rig.teams)
        .unwrap_err();
    assert!(error.starts_with("Only your own agents"), "{error}");

    let saved = rig
        .agents
        .create("sample-review", Content::Raw(text), &rig.teams)
        .unwrap();
    assert_eq!(
        saved["replaces"],
        json!({"source":"plugin","plugin":"sample"})
    );
    assert_eq!(saved["agent"]["source"], "user");
    let deleted = rig
        .agents
        .delete("sample-review", None, &rig.teams)
        .unwrap();
    assert_eq!(
        deleted["restored"],
        json!({"source":"plugin","plugin":"sample"})
    );
}

#[test]
fn deleting_names_the_team_templates_that_still_use_it() {
    let rig = rig();
    rig.agents
        .create(
            "postgis",
            form(json!({"description":"d","instructions":"x"})),
            &rig.teams,
        )
        .unwrap();
    let team = rig
        .teams
        .save(&json!({"name":"GIS","agents":["postgis"]}), &rules())
        .unwrap();
    let deleted = rig.agents.delete("postgis", None, &rig.teams).unwrap();
    assert_eq!(
        deleted["teams"],
        json!([{"id":team["template"]["id"],"name":"GIS"}])
    );
    assert_eq!(deleted["restored"], Value::Null);
    assert_eq!(
        rig.teams.view()["templates"][0]["agents"],
        json!(["postgis"])
    );
}

#[test]
fn an_import_copies_the_file_unchanged_under_its_own_name_after_the_same_checks() {
    let rig = rig();
    let downloads = rig.home.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let source = |name: &str, bytes: &[u8]| {
        let path = downloads.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let good = source("my-agent.md", SQL.as_bytes());
    let saved = rig.agents.import(&good, &rig.teams).unwrap();
    assert_eq!(saved["status"], "ok");
    assert_eq!(saved["agent"]["name"], "my-agent");
    assert_eq!(saved["agent"]["description"], "Old");
    assert_eq!(rig.file("my-agent"), SQL);
    let again = rig.agents.import(&good, &rig.teams).unwrap_err();
    assert_eq!(again, "You already have an agent named \"my-agent\".");

    let error = rig
        .agents
        .import(&source("bad name.md", SQL.as_bytes()), &rig.teams)
        .unwrap_err();
    assert!(error.contains("is not an agent name"), "{error}");
    let error = rig
        .agents
        .import(&source("broken.md", b"no frontmatter"), &rig.teams)
        .unwrap_err();
    assert!(error.starts_with("The file would not load"), "{error}");
    let large = format!("---\ndescription: d\n---\n{}", "x".repeat(MAX_AGENT_FILE));
    let error = rig
        .agents
        .import(&source("large.md", large.as_bytes()), &rig.teams)
        .unwrap_err();
    assert!(error.contains("at most 32 KiB"), "{error}");
    let error = rig
        .agents
        .import(
            &source("latin.md", b"---\ndescription: caf\xe9\n---\nbody"),
            &rig.teams,
        )
        .unwrap_err();
    assert_eq!(error, "The file is not UTF-8 text.");
    assert_eq!(rig.folder(), ["my-agent.md"]);
}

#[test]
fn the_tool_catalogue_puts_every_tool_in_a_group() {
    let catalogue = tools();
    assert_eq!(catalogue["groups"], json!(TOOL_GROUPS));
    let listed = catalogue["tools"].as_array().unwrap();
    let mut names = HashSet::new();
    for tool in listed {
        let name = tool["name"].as_str().unwrap();
        assert!(names.insert(name), "{name} twice");
        assert!(tool_name(name).is_some(), "{name}");
        let group = tool["group"].as_str().unwrap();
        assert!(TOOL_GROUPS.contains(&group), "{name} is in {group}");
        let summary = tool["summary"].as_str().unwrap();
        assert!(
            summary.ends_with('.') && summary.chars().count() <= 201,
            "{name}: {summary}"
        );
    }
    let group = |name: &str| {
        listed
            .iter()
            .find(|tool| tool["name"] == name)
            .map(|tool| tool["group"].as_str().unwrap().to_owned())
    };
    assert_eq!(group("read_file").as_deref(), Some("read"));
    assert_eq!(group("edit_file").as_deref(), Some("edit"));
    assert_eq!(group("run_command").as_deref(), Some("commands"));
    assert_eq!(group("delegate_task").as_deref(), Some("delegation"));
    assert_eq!(group("web_fetch").as_deref(), Some("web"));
}

#[test]
fn the_list_says_where_each_agent_comes_from_and_what_the_budget_leaves_out() {
    let rig = rig();
    let list = rig.agents.list();
    assert_eq!(list["budget"]["max"], MAX_CHOICES);
    let app = row(&list, "gis-crs-reviewer");
    assert_eq!(
        (app["source"].as_str(), app["bundled"].as_bool()),
        (Some("app"), Some(true))
    );
    assert_eq!(app["plugin"], Value::Null);
    assert!(app["color"].is_string() && app["icon"].is_string());
    assert!(list["agents"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["overBudget"] == false));

    // Nine long descriptions do not all fit: the ones the model is not offered are marked.
    for index in 0..9 {
        rig.put(
            &format!("long-{index}"),
            &format!("---\ndescription: {}\n---\nbody\n", "d".repeat(1000)),
        );
    }
    let list = rig.agents.list();
    let used = list["budget"]["used"].as_u64().unwrap() as usize;
    assert!(used <= MAX_CHOICES, "{used}");
    assert_eq!(row(&list, "long-0")["overBudget"], false);
    assert_eq!(row(&list, "long-8")["overBudget"], true);
    let offered = rig
        .agents
        .for_delegation(None)
        .0
        .into_iter()
        .map(|agent| agent.name)
        .collect::<Vec<_>>();
    let fitting = list["agents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["enabled"] == true && row["overBudget"] == false)
        .map(|row| row["name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(offered, fitting);
}
