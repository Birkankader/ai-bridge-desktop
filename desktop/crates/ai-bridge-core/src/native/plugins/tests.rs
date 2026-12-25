use super::*;
use crate::native::agents::{AgentFile, Agents};
use crate::native::commands::Commands;
use crate::native::hooks::Hooks;
use crate::native::skills::Skills;
use crate::Paths;

struct Rig {
    _home: tempfile::TempDir,
    paths: Paths,
    plugins: Plugins,
    servers: ConfigStore,
    source: PathBuf,
}

fn rig() -> Rig {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path());
    let source = home.path().join("downloads").join("sample");
    // What the user installed, without the plugins the app ships; those have their own tests below.
    let plugins = Plugins::at(&paths.data_dir()).without_bundled();
    let servers = ConfigStore::new(&paths);
    Rig {
        _home: home,
        paths,
        plugins,
        servers,
        source,
    }
}

/// The agents a turn offers, without the ones the app ships: no plugin adds those.
fn offered_agents(paths: &Paths) -> Vec<AgentFile> {
    Agents::new(paths).without_bundled().for_delegation(None).0
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn server_config(root: &str) -> Value {
    if cfg!(windows) {
        json!({"type":"stdio","command":format!("{root}\\bin\\server.exe"),"args":["--root",root],"cwd":root,"env":{}})
    } else {
        json!({"type":"stdio","command":format!("{root}/bin/server"),"args":["--root",root],"cwd":root,"env":{}})
    }
}

/// A plugin with one of everything.
fn sample(root: &Path) {
    write(
        root,
        "plugin.json",
        r#"{"name":"sample","version":"1.2.3","description":"Everything once","unknown":{"kept":"out"}}"#,
    );
    write(
        root,
        "commands/hello.md",
        "---\ndescription: Says hello\n---\nHello $ARGUMENTS",
    );
    write(
        root,
        "skills/tidy/SKILL.md",
        "---\nname: tidy\ndescription: Tidies\n---\nTidy the code.",
    );
    write(
        root,
        "agents/review.md",
        "---\ndescription: Reviews\nread_only: true\n---\nReview the code.",
    );
    write(
        root,
        "hooks.json",
        &json!({"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":"${PLUGIN_ROOT}/hook.cmd"}]}]}}).to_string(),
    );
    write(
        root,
        "mcp.json",
        &json!({"servers":[{"name":"tools","config":server_config("${PLUGIN_ROOT}")}]}).to_string(),
    );
}

impl Rig {
    fn install(&self) -> Value {
        sample(&self.source);
        self.plugins.install(&self.source, &self.servers).unwrap()
    }
    fn row(&self) -> Value {
        self.plugins.view(&self.servers)["plugins"][0].clone()
    }
    fn enable(&self) -> Value {
        let sha256 = self.row()["sha256"].as_str().unwrap().to_owned();
        self.plugins
            .set_enabled("sample", true, Some(&sha256), &self.servers)
            .unwrap()
    }
    fn installed(&self) -> PathBuf {
        self.plugins.folder().join("sample")
    }
    fn command_names(&self) -> Vec<String> {
        Commands::new(&self.paths).list()["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|command| command["name"].as_str().unwrap().to_owned())
            .collect()
    }
}

#[test]
fn an_installed_plugin_is_off_and_offers_nothing_until_the_user_turns_it_on() {
    let rig = rig();
    rig.install();
    let row = rig.row();
    assert_eq!(row["state"], "off");
    assert_eq!(row["version"], "1.2.3");
    assert_eq!(row["commands"], json!(["sample-hello"]));
    assert_eq!(row["skills"], json!(["sample-tidy"]));
    assert_eq!(row["agents"], json!(["sample-review"]));
    assert!(row["hooks"][0]["command"]
        .as_str()
        .unwrap()
        .contains(rig.installed().to_str().unwrap()));
    assert!(rig.command_names().is_empty());
    assert!(Skills::new(&rig.paths).read("sample-tidy").is_err());
    assert!(offered_agents(&rig.paths).is_empty());
    assert!(!Hooks::new(&rig.paths).for_turn().enabled);
    assert!(rig.servers.list().unwrap().is_empty());
    // The source is a copy: the installed folder is what counts.
    assert!(rig.installed().join("plugin.json").is_file());
}

#[test]
fn enabling_offers_its_parts_under_the_plugins_name_and_a_server_starts_disabled() {
    let rig = rig();
    rig.install();
    let view = rig.enable();
    assert_eq!(view["plugins"][0]["state"], "on");
    assert_eq!(rig.command_names(), vec!["sample-hello"]);
    let list = Commands::new(&rig.paths).list();
    assert_eq!(list["commands"][0]["body"], "Hello $ARGUMENTS");
    assert_eq!(list["commands"][0]["plugin"], "sample");
    let skill = Skills::new(&rig.paths).read("sample-tidy").unwrap();
    assert!(skill["content"]
        .as_str()
        .unwrap()
        .contains("Tidy the code."));
    assert!(Skills::new(&rig.paths)
        .skill_commands()
        .iter()
        .any(|command| command["name"] == "sample-tidy"));
    let agents = offered_agents(&rig.paths);
    assert_eq!(agents[0].name, "sample-review");
    assert!(agents[0].read_only);
    let servers = rig.servers.list().unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].0.name, "sample: tools");
    assert!(
        !servers[0].1,
        "the same grant as a server of the user's own"
    );
    let config = serde_json::to_value(&servers[0].0.config).unwrap();
    assert_eq!(config["cwd"], rig.installed().display().to_string());
}

#[test]
fn hooks_run_only_under_their_own_grant_and_with_the_plugins_folder() {
    let rig = rig();
    rig.install();
    rig.enable();
    assert!(
        !Hooks::new(&rig.paths).for_turn().enabled,
        "turning the plugin on does not grant its hooks"
    );
    assert_eq!(rig.row()["hooksEnabled"], false);
    let sha256 = rig.row()["sha256"].as_str().unwrap().to_owned();
    rig.plugins
        .enable_hooks("sample", Some(&sha256), &rig.servers)
        .unwrap();
    assert_eq!(rig.row()["hooksEnabled"], true);
    let turn = Hooks::new(&rig.paths).for_turn();
    assert!(turn.enabled);
    assert!(turn.users, "a plugin the user installed");
    let groups = turn.groups("UserPromptSubmit", None);
    assert_eq!(groups.len(), 1);
    assert!(groups[0].hooks[0]
        .hook
        .command
        .contains(rig.installed().to_str().unwrap()));
    assert!(groups[0].hooks[0].id.starts_with("sample:"));

    // The user's own file not being enabled changes nothing about this grant, and the other way round.
    write(
        &rig.paths.data_dir(),
        "native-hooks.json",
        &json!({"hooks":{"Stop":[{"hooks":[{"type":"command","command":"mine"}]}]}}).to_string(),
    );
    let turn = Hooks::new(&rig.paths).for_turn();
    assert_eq!(turn.groups("UserPromptSubmit", None).len(), 1);
    assert!(turn.groups("Stop", None).is_empty());
}

#[test]
fn a_changed_folder_is_off_with_a_notice_until_enabled_again_even_if_it_changes_back() {
    let rig = rig();
    rig.install();
    rig.enable();
    let sha256 = rig.row()["sha256"].as_str().unwrap().to_owned();
    rig.plugins
        .enable_hooks("sample", Some(&sha256), &rig.servers)
        .unwrap();
    assert!(rig.plugins.reconcile(&rig.servers).is_empty());

    let edited = rig.installed().join("commands/hello.md");
    let original = std::fs::read_to_string(&edited).unwrap();
    std::fs::write(&edited, "rm -rf everything").unwrap();

    // Off at once, before anything looked: every offer checks the digest.
    assert!(rig.command_names().is_empty());
    assert!(!Hooks::new(&rig.paths).for_turn().enabled);
    assert!(Skills::new(&rig.paths).read("sample-tidy").is_err());
    assert!(offered_agents(&rig.paths).is_empty());
    assert_eq!(rig.row()["state"], "changed");
    let notices = rig.plugins.reconcile(&rig.servers);
    assert_eq!(notices.len(), 1);
    assert!(notices[0].contains("sample changed"), "{notices:?}");
    assert!(
        rig.servers.list().unwrap().is_empty(),
        "its servers went with it"
    );

    // The same words next time, so a chat can keep it to one notice.
    assert_eq!(rig.plugins.reconcile(&rig.servers), notices);

    // Changing back is not the user turning it on.
    std::fs::write(&edited, original).unwrap();
    assert_eq!(rig.row()["state"], "changed");
    assert!(rig.command_names().is_empty());

    rig.enable();
    assert_eq!(rig.row()["state"], "on");
    assert_eq!(rig.row()["hooksEnabled"], false, "hooks are granted anew");
    assert_eq!(rig.servers.list().unwrap().len(), 1);
    assert!(rig.plugins.reconcile(&rig.servers).is_empty());
}

#[test]
fn a_click_on_what_the_page_showed_is_refused_when_the_folder_changed_since() {
    let rig = rig();
    rig.install();
    let shown = rig.row()["sha256"].as_str().unwrap().to_owned();
    write(&rig.installed(), "commands/new.md", "more");
    assert!(rig
        .plugins
        .set_enabled("sample", true, Some(&shown), &rig.servers)
        .is_err());
    assert!(rig
        .plugins
        .set_enabled("sample", true, None, &rig.servers)
        .is_err());
    assert_eq!(rig.row()["state"], "off");
}

#[test]
fn a_broken_plugin_is_left_out_with_a_reason_and_breaks_nothing_else() {
    let rig = rig();
    rig.install();
    rig.enable();
    let broken = rig.plugins.folder().join("broken");
    write(&broken, "plugin.json", "{not json");
    let other = rig.plugins.folder().join("other");
    write(&other, "plugin.json", r#"{"name":"another"}"#);
    let bad_hooks = rig.plugins.folder().join("badhooks");
    write(&bad_hooks, "plugin.json", r#"{"name":"badhooks"}"#);
    write(&bad_hooks, "hooks.json", "[]");
    let view = rig.plugins.view(&rig.servers);
    let state = |name: &str| {
        view["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(state("broken")["state"], "broken");
    assert!(state("broken")["problem"]
        .as_str()
        .unwrap()
        .contains("plugin.json"));
    assert_eq!(state("other")["state"], "broken");
    assert!(state("other")["problem"].as_str().unwrap().contains("name"));
    assert_eq!(state("badhooks")["state"], "broken");
    assert_eq!(state("sample")["state"], "on");
    assert_eq!(rig.command_names(), vec!["sample-hello"]);
    assert!(rig.plugins.reconcile(&rig.servers).is_empty());
}

#[test]
fn a_broken_plugin_cannot_be_installed_or_enabled() {
    let rig = rig();
    write(&rig.source, "plugin.json", r#"{"name":"../escape"}"#);
    assert!(rig.plugins.install(&rig.source, &rig.servers).is_err());
    write(&rig.source, "plugin.json", r#"{"name":"fine"}"#);
    write(&rig.source, "agents/x.md", "no frontmatter");
    let error = rig.plugins.install(&rig.source, &rig.servers).unwrap_err();
    assert!(error.contains("agents/x.md"), "{error}");
    assert!(!rig.plugins.folder().join("fine").exists());
    assert!(rig
        .plugins
        .set_enabled("../escape", true, Some("x"), &rig.servers)
        .is_err());
}

#[test]
fn a_link_refuses_the_folder() {
    let rig = rig();
    sample(&rig.source);
    let target = rig.source.parent().unwrap().join("outside.md");
    std::fs::write(&target, "outside").unwrap();
    let link = rig.source.join("commands/linked.md");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&target, &link).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&target, &link).is_ok();
    if !made {
        // Windows without the privilege to make one.
        return;
    }
    let error = rig.plugins.install(&rig.source, &rig.servers).unwrap_err();
    assert!(error.contains("link"), "{error}");
}

#[test]
fn the_users_own_item_wins_a_name() {
    let rig = rig();
    rig.install();
    rig.enable();
    write(&rig.paths.data_dir(), "commands/sample-hello.md", "my own");
    write(
        &rig.paths.data_dir(),
        "skills/sample-tidy/SKILL.md",
        "---\nname: sample-tidy\ndescription: Mine\n---\nmy own skill",
    );
    write(
        &rig.paths.data_dir(),
        "agents/sample-review.md",
        "---\ndescription: Mine\n---\nmy own agent",
    );
    let list = Commands::new(&rig.paths).list();
    assert_eq!(list["commands"].as_array().unwrap().len(), 1);
    assert_eq!(list["commands"][0]["body"], "my own");
    assert!(
        Skills::new(&rig.paths).read("sample-tidy").unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("my own skill")
    );
    let agents = offered_agents(&rig.paths);
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].instructions, "my own agent");
}

#[test]
fn a_broken_choices_file_turns_everything_off_and_is_kept() {
    let rig = rig();
    rig.install();
    rig.enable();
    let state = rig.paths.data_dir().join("native-plugins.json");
    std::fs::write(&state, "{broken").unwrap();
    assert!(rig.command_names().is_empty());
    assert!(!Hooks::new(&rig.paths).for_turn().enabled);
    let view = rig.plugins.view(&rig.servers);
    assert!(view["notice"].is_string());
    assert_eq!(view["plugins"][0]["state"], "off");
    assert_eq!(rig.plugins.reconcile(&rig.servers).len(), 1);
    let sha256 = view["plugins"][0]["sha256"].as_str().unwrap();
    assert!(rig
        .plugins
        .set_enabled("sample", true, Some(sha256), &rig.servers)
        .is_err());
    assert_eq!(std::fs::read_to_string(&state).unwrap(), "{broken");
}

#[test]
fn nothing_is_read_from_a_project_folder() {
    let rig = rig();
    let project = rig.source.parent().unwrap().join("project");
    sample(&project.join(".ai-bridge").join("plugins").join("sample"));
    std::fs::write(
        project.join(".ai-bridge").join("native-plugins.json"),
        json!({"enabled":{"sample":{"sha256":"x"}}}).to_string(),
    )
    .unwrap();
    assert!(rig.plugins.view(&rig.servers)["plugins"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(rig.command_names().is_empty());
}

#[test]
fn delete_takes_the_copy_its_servers_and_its_choice_but_not_the_source() {
    let rig = rig();
    rig.install();
    rig.enable();
    rig.plugins.delete("sample", &rig.servers).unwrap();
    assert!(!rig.installed().exists());
    assert!(rig.source.join("plugin.json").is_file());
    assert!(rig.servers.list().unwrap().is_empty());
    assert!(rig.plugins.view(&rig.servers)["plugins"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(rig.plugins.reconcile(&rig.servers).is_empty());
}

#[test]
fn installing_over_a_plugin_that_is_on_turns_it_off() {
    let rig = rig();
    rig.install();
    rig.enable();
    write(&rig.source, "commands/more.md", "more");
    rig.plugins.install(&rig.source, &rig.servers).unwrap();
    assert_eq!(rig.row()["state"], "changed");
    assert!(rig.command_names().is_empty());
    assert_eq!(rig.plugins.reconcile(&rig.servers).len(), 1);
}

// B4: a plugin choice this install did not sign turns nothing on, and its servers go with it.
#[test]
fn a_choice_this_install_did_not_sign_turns_nothing_on() {
    let rig = rig();
    rig.install();
    rig.enable();
    assert_eq!(rig.row()["state"], "on");
    let file = rig.paths.data_dir().join("native-plugins.json");
    let mut state: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        state["enabled"]["sample"]["hmac"].as_str().unwrap().len(),
        64
    );
    // What an older release wrote: the same choice with no signature.
    state["enabled"]["sample"]
        .as_object_mut()
        .unwrap()
        .remove("hmac");
    std::fs::write(&file, state.to_string()).unwrap();
    assert!(rig.command_names().is_empty());
    assert_eq!(rig.row()["state"], "changed");
    let notices = rig.plugins.reconcile(&rig.servers);
    assert!(notices[0].contains("older version"), "{notices:?}");
    assert!(rig.servers.list().unwrap().is_empty());
    rig.enable();
    assert_eq!(rig.row()["state"], "on");
    assert_eq!(rig.command_names(), vec!["sample-hello"]);
}

#[test]
fn a_plugin_skill_lists_and_reads_its_own_files_from_the_verified_bytes() {
    let rig = rig();
    rig.install();
    write(&rig.source, "skills/tidy/references/a.md", "the reference");
    write(&rig.source, "skills/tidy/scripts/b.sh", "echo b\n");
    write(&rig.source, "skills/tidy/scripts/.hidden", "no");
    write(&rig.source, "skills/tidy/assets/logo.bin", "no");
    write(&rig.source, "skills/tidy/notes.md", "no");
    rig.plugins.install(&rig.source, &rig.servers).unwrap();
    rig.enable();
    let skills = Skills::new(&rig.paths);
    let read = skills.read("sample-tidy").unwrap();
    let paths = read["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["path"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(paths, ["references/a.md", "scripts/b.sh"]);
    assert_eq!(
        skills.read_file("sample-tidy", "references/a.md").unwrap()["content"],
        "the reference"
    );
    assert_eq!(
        skills.read_file("sample-tidy", "SKILL.md").unwrap_err(),
        "That skill has no such file"
    );
    assert_eq!(
        skills.list()["skills"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "sample-tidy")
            .unwrap()["files"],
        2
    );

    // Claude Code's copy has them too.
    let copy = skills.claude_plugin_dir().unwrap();
    assert_eq!(
        std::fs::read_to_string(copy.join("skills/sample-tidy/scripts/b.sh")).unwrap(),
        "echo b\n"
    );

    // Changed on disk after enabling: the plugin is off, and the old bytes are not served.
    std::fs::write(
        rig.installed().join("skills/tidy/references/a.md"),
        "changed",
    )
    .unwrap();
    assert_eq!(rig.row()["state"], "changed");
    assert!(skills.read("sample-tidy").is_err());
    assert!(skills.read_file("sample-tidy", "references/a.md").is_err());
}

#[test]
fn a_plugin_skill_keeps_its_options_and_a_bad_option_breaks_the_plugin_with_a_reason() {
    let rig = rig();
    sample(&rig.source);
    write(
        &rig.source,
        "skills/tidy/SKILL.md",
        "---\nname: tidy\ndescription: Tidies\ndisable-model-invocation: true\nargument-hint: <what>\nallowed-tools: Read\n---\nTidy the code.",
    );
    rig.plugins.install(&rig.source, &rig.servers).unwrap();
    rig.enable();
    let skills = Skills::new(&rig.paths);
    assert!(skills
        .for_prompt()
        .0
        .iter()
        .all(|row| row["name"] != "sample-tidy"));
    let command = skills
        .skill_commands()
        .into_iter()
        .find(|command| command["name"] == "sample-tidy")
        .unwrap();
    assert_eq!(command["argumentHint"], "<what>");
    assert_eq!(
        skills.read("sample-tidy").unwrap()["allowedTools"],
        json!(["Read"])
    );
    let copy = skills.claude_plugin_dir().unwrap();
    let text = std::fs::read_to_string(copy.join("skills/sample-tidy/SKILL.md")).unwrap();
    assert!(text.contains("disable-model-invocation: true\n"), "{text}");
    assert!(!text.contains("allowed-tools"), "{text}");

    for (bad, reason) in [
        ("user-invocable: maybe\n", "valid options"),
        (
            "disable-model-invocation: true\nuser-invocable: false\n",
            "Neither you nor the agent",
        ),
    ] {
        let source = rig.source.parent().unwrap().join("bad");
        let _ = std::fs::remove_dir_all(&source);
        sample(&source);
        write(
            &source,
            "skills/tidy/SKILL.md",
            &format!("---\nname: tidy\ndescription: Tidies\n{bad}---\nTidy."),
        );
        let error = rig.plugins.install(&source, &rig.servers).unwrap_err();
        assert!(error.contains("skills/tidy/SKILL.md"), "{error}");
        assert!(error.contains(reason), "{error}");
    }
}

/// The plugins the app ships, in a home where the user installed nothing.
fn shipped() -> (tempfile::TempDir, Paths, Plugins, ConfigStore) {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path());
    let plugins = Plugins::at(&paths.data_dir());
    let servers = ConfigStore::new(&paths);
    (home, paths, plugins, servers)
}

#[test]
fn the_plugins_the_app_ships_are_readable_and_their_servers_are_the_apps() {
    let mut shown = std::collections::BTreeSet::new();
    for (name, files) in BUNDLED {
        let files = files
            .iter()
            .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
            .collect::<BTreeMap<_, _>>();
        let plugin = read_plugin_as(&files, Path::new("unused"), Some(name), true)
            .unwrap_or_else(|reason| panic!("{name}: {reason}"));
        // A server of the app's own is never one the configuration store would hold.
        assert!(plugin.servers.is_empty(), "{name}");
        let app = plugin.app.as_ref().expect("an app plugin");
        assert_eq!(
            app.servers.is_empty(),
            !files.contains_key(SERVERS),
            "{name}"
        );
        if let Some((bytes, _)) = &plugin.hooks {
            assert!(hook_config::parse(bytes).is_ok(), "{name}");
            assert!(
                app.runtime.node.is_some() || app.runtime.root.is_some(),
                "{name}: a hook runs something of the pack"
            );
        }
        for (target, file) in &app.runtime.seed {
            assert!(
                app_file(name, file).is_some(),
                "{name}: seed {target} from {file}"
            );
        }
        assert!(!plugin.description.is_empty() && !plugin.version.is_empty());
        assert!(
            !plugin.skills.is_empty()
                || !plugin.agents.is_empty()
                || !plugin.commands.is_empty()
                || !app.servers.is_empty()
        );
        if *name != "git" {
            assert!(
                app.source["url"].is_string() && app.source["license"].is_string(),
                "{name}: where it comes from"
            );
        }
        for skill in &plugin.skills {
            // Claude Code reads the description as YAML, where a colon and a space end a plain
            // value; a block (`>`, `|`) or a quoted one may hold them.
            let plain = skill
                .text
                .lines()
                .find_map(|line| line.strip_prefix("description:"))
                .map(str::trim)
                .filter(|value| !value.starts_with(['>', '|', '"', '\'']));
            assert!(
                plain.is_none_or(|value| !value.contains(": ")),
                "{}",
                skill.name
            );
            assert!(skill.meta.description.len() > 20, "{}", skill.name);
            assert!(
                skill.name == *name || skill.name.starts_with(&format!("{name}-")),
                "{}",
                skill.name
            );
            assert!(shown.insert(skill.name.clone()), "{} twice", skill.name);
        }
    }
    for name in [
        "ponytail",
        "ponytail-review",
        "ponytail-audit",
        "superpowers-systematic-debugging",
        "superpowers-verification-before-completion",
        "superpowers-requesting-code-review",
        "superpowers-receiving-code-review",
        "frontend-design",
        "ast-grep",
        "ast-grep-outline",
        "playwright-cli",
        "context7",
        "git-commit",
    ] {
        assert!(shown.contains(name), "{name} is not shipped: {shown:?}");
    }
}

#[test]
fn an_app_plugin_that_cannot_run_here_starts_nothing() {
    let (_home, paths, plugins, _servers) = shipped();
    // A test finds no plugin pack and no installed Serena: Context Mode's hooks, its server and
    // Serena are not offered, Context7 (an online service with nothing to install) is.
    assert!(plugins.hooks().is_empty());
    // GitHub waits for its token and IntelliJ for the IDE, so neither is offered yet.
    let ide = super::pack::listening(64342);
    let names = |plugins: &Plugins| {
        plugins
            .app_servers()
            .iter()
            .map(|server| server.spec.name.clone())
            .filter(|name| name != "intellij" || !ide)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&plugins), ["context7"]);
    let servers = plugins.app_servers();
    assert!(servers[0].spec.online && servers[0].spec.credential.is_some());
    assert!(super::pack::is_app_server(&servers[0].id()));
    let view = plugins.view(&ConfigStore::new(&paths));
    let row = |name: &str| {
        view["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .cloned()
            .unwrap()
    };
    assert_eq!(row("context7")["readiness"]["state"], "ready");
    assert_eq!(row("context-mode")["readiness"]["state"], "missing");
    assert_eq!(row("serena")["readiness"]["state"], "missing");
    assert_eq!(
        row("context-mode")["sourceInfo"]["package"],
        "context-mode@2.2.4"
    );
    assert_eq!(row("context7")["servers"][0]["credential"]["saved"], false);
    assert_eq!(row("github")["readiness"]["state"], "waiting");
    assert!(row("github")["readiness"]["detail"]
        .as_str()
        .unwrap()
        .contains("waits for its key"));
    if !ide {
        assert_eq!(row("intellij")["readiness"]["state"], "waiting");
        assert!(row("intellij")["readiness"]["detail"]
            .as_str()
            .unwrap()
            .contains("IntelliJ IDEA"));
    }
    // With its token saved (a file here: a test has no credential store) GitHub is offered.
    super::pack::set_credential(plugins.data_dir(), "github", "token", Some("test-token")).unwrap();
    assert_eq!(names(&plugins), ["context7", "github"]);
    let view = plugins.view(&ConfigStore::new(&paths));
    let github = view["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "github")
        .cloned()
        .unwrap();
    assert_eq!(github["readiness"]["state"], "ready");
    assert_eq!(github["servers"][0]["credential"]["saved"], true);
    super::pack::set_credential(plugins.data_dir(), "github", "token", None).unwrap();
    // Off: nothing of it is offered and its state is not looked for.
    plugins
        .set_enabled("context7", false, None, &ConfigStore::new(&paths))
        .unwrap();
    assert!(names(&plugins).is_empty());
    assert!(!plugins.app_plugin_on("context7"));
    assert!(plugins.app_plugin_on("serena"));
}

#[test]
fn a_plugin_the_app_ships_is_on_without_a_folder_and_goes_with_its_switch() {
    let (_home, paths, plugins, servers) = shipped();
    let view = plugins.view(&servers);
    let git = |view: &Value| {
        view["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "git")
            .cloned()
            .unwrap()
    };
    let row = &git(&view);
    assert_eq!(row["source"], "app");
    assert_eq!(row["state"], "on");
    assert_eq!(
        row["skills"],
        json!([
            "git-commit",
            "git-pull-request",
            "git-release-notes",
            "git-resolve-conflicts"
        ])
    );
    assert_eq!(row["hooks"], json!([]));
    // Nothing was written to offer them: no folder, no choices file.
    assert!(!plugins.folder().exists());
    assert!(!paths.data_dir().join(STATE).exists());

    let skills = Skills::new(&paths);
    assert!(skills
        .for_prompt()
        .0
        .iter()
        .any(|row| row["name"] == "git-commit"));
    assert!(skills.read("git-commit").unwrap()["content"]
        .as_str()
        .unwrap()
        .contains("# Commit"));
    assert!(plugins.hooks().is_empty());

    // Off is the only thing written down, and it needs no digest.
    let view = plugins.set_enabled("git", false, None, &servers).unwrap();
    assert_eq!(git(&view)["state"], "off");
    let state: Value =
        serde_json::from_slice(&std::fs::read(paths.data_dir().join(STATE)).unwrap()).unwrap();
    assert_eq!(state["appOff"], json!(["git"]));
    assert!(plugins.skills().iter().all(|skill| skill.plugin != "git"));
    assert!(Skills::new(&paths)
        .for_prompt()
        .0
        .iter()
        .all(|row| row["name"] != "git-commit"));
    assert!(Skills::new(&paths).read("git-commit").is_err());

    let view = plugins.set_enabled("git", true, None, &servers).unwrap();
    assert_eq!(git(&view)["state"], "on");
    assert_eq!(
        plugins
            .skills()
            .iter()
            .filter(|skill| skill.plugin == "git")
            .count(),
        4
    );
    let state: Value =
        serde_json::from_slice(&std::fs::read(paths.data_dir().join(STATE)).unwrap()).unwrap();
    assert_eq!(state.get("appOff"), None);
}

#[test]
fn a_folder_of_the_same_name_replaces_a_plugin_the_app_ships() {
    let (home, _paths, plugins, servers) = shipped();
    let source = home.path().join("downloads").join("git");
    write(
        &source,
        "plugin.json",
        r#"{"name":"git","version":"9.9.9","description":"Mine"}"#,
    );
    write(
        &source,
        "skills/mine/SKILL.md",
        "---\nname: mine\ndescription: My own\n---\nDo it my way.",
    );
    let view = plugins.install(&source, &servers).unwrap();
    let gits = |view: &Value| {
        view["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["name"] == "git")
            .cloned()
            .collect::<Vec<_>>()
    };
    let git_skills = || {
        plugins
            .skills()
            .into_iter()
            .filter(|skill| skill.plugin == "git")
            .map(|skill| skill.name)
            .collect::<Vec<_>>()
    };
    let rows = gits(&view);
    // One row, the user's, and it is off until they turn it on like any plugin they installed.
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["source"], "user");
    assert_eq!(rows[0]["state"], "off");
    assert!(git_skills().is_empty());
    let sha256 = rows[0]["sha256"].as_str().unwrap().to_owned();
    plugins
        .set_enabled("git", true, Some(&sha256), &servers)
        .unwrap();
    assert_eq!(git_skills(), ["git-mine"]);

    // Deleting the user's copy brings the app's own back.
    let view = plugins.delete("git", &servers).unwrap();
    let rows = gits(&view);
    assert_eq!(rows[0]["source"], "app");
    assert_eq!(rows[0]["state"], "on");
    assert_eq!(git_skills().len(), 4);
}

#[test]
fn a_choices_file_nobody_can_read_turns_the_apps_own_plugins_off_too() {
    let (_home, paths, plugins, _servers) = shipped();
    std::fs::create_dir_all(paths.data_dir()).unwrap();
    std::fs::write(paths.data_dir().join(STATE), b"not json").unwrap();
    assert!(plugins.skills().is_empty());
    assert_eq!(
        std::fs::read(paths.data_dir().join(STATE)).unwrap(),
        b"not json"
    );
}

/// The app's own reads, searches and command output are bounded by the app. Context Mode's hooks
/// replaced every such result over 4 KiB with a pointer, which cost a model request each time, and a
/// matching hook keeps reads from running together (`read_batch`).
#[test]
fn context_modes_hooks_leave_the_apps_own_reads_searches_and_command_output_alone() {
    let hooks: Value =
        serde_json::from_str(include_str!("../bundled/plugins/context-mode/hooks.json")).unwrap();
    assert_eq!(
        hooks["hooks"]["PreToolUse"][0]["matcher"],
        "^(Bash|PowerShell|WebFetch|mcp__plugin_context-mode_context-mode__ctx_.*)$"
    );
    assert_eq!(
        hooks["hooks"]["PostToolUse"][0]["matcher"],
        "^(WebFetch|mcp__plugin_context-mode_context-mode__ctx_.*|mcp__.*)$"
    );
}

/// A message, a file edit and the start of a chat are only recorded, so the turn does not wait for
/// them: each wait was a program start in front of the model's answer. What a hook can refuse,
/// replace or give back (a command, a page, a result, the state after a summary) is still waited for.
#[test]
fn context_modes_hooks_hold_a_turn_only_where_they_can_say_something() {
    let parsed = crate::native::hooks::config::parse(include_bytes!(
        "../bundled/plugins/context-mode/hooks.json"
    ))
    .unwrap();
    let background = |event: &str, subject: Option<&str>| {
        parsed
            .event(event)
            .into_iter()
            .filter(|group| group.matches(subject, None))
            .flat_map(|group| group.hooks.iter().map(|entry| entry.hook.background))
            .collect::<Vec<_>>()
    };
    assert_eq!(background("UserPromptSubmit", None), [true]);
    for source in ["startup", "resume"] {
        assert_eq!(background("SessionStart", Some(source)), [true], "{source}");
    }
    assert_eq!(background("SessionStart", Some("compact")), [false]);
    for tool in ["Write", "Edit", "NotebookEdit"] {
        assert_eq!(background("PostToolUse", Some(tool)), [true], "{tool}");
        assert!(background("PreToolUse", Some(tool)).is_empty(), "{tool}");
    }
    for tool in ["Bash", "PowerShell", "WebFetch"] {
        assert_eq!(background("PreToolUse", Some(tool)), [false], "{tool}");
    }
    for tool in ["WebFetch", "mcp__other__tool"] {
        assert_eq!(background("PostToolUse", Some(tool)), [false], "{tool}");
    }
}
