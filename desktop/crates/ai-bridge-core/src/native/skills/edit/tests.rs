use super::super::MAX_SKILL_PROMPT;
use super::*;
use crate::native::mcp::config::ConfigStore;
use crate::native::plugins::Plugins;
use crate::Paths;

struct Rig {
    home: tempfile::TempDir,
    skills: Skills,
}

fn rig() -> Rig {
    let home = tempfile::tempdir().unwrap();
    let skills = Skills::new(&Paths::new(home.path()));
    Rig { home, skills }
}

impl Rig {
    fn data_dir(&self) -> PathBuf {
        Paths::new(self.home.path()).data_dir()
    }
    fn skill(&self, name: &str) -> PathBuf {
        self.data_dir().join("skills").join(name)
    }
    fn text(&self, name: &str) -> String {
        std::fs::read_to_string(self.skill(name).join(FILE_NAME)).unwrap()
    }
    fn put(&self, name: &str, relative: &str, bytes: &[u8]) {
        let path = self.skill(name).join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    fn sha(&self, name: &str) -> String {
        frontmatter::digest(&std::fs::read(self.skill(name).join(FILE_NAME)).unwrap())
    }
    /// The skill folders, temporary ones included.
    fn folders(&self) -> Vec<String> {
        let mut names = std::fs::read_dir(self.data_dir().join("skills"))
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
    /// A folder in the user's downloads with these files.
    fn download(&self, folder: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = self.home.path().join("downloads").join(folder);
        for (relative, bytes) in files {
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        std::fs::create_dir_all(&root).unwrap();
        root
    }
    fn create(&self, name: &str) -> Value {
        self.skills
            .create(
                name,
                form(json!({"description":"Tidies","instructions":"Tidy it."})),
            )
            .unwrap()
    }
}

fn form(payload: Value) -> Content {
    content(&payload).unwrap()
}

fn paths_of(detail: &Value) -> Vec<String> {
    detail["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap().to_owned())
        .collect()
}

/// A link to a folder that needs no privilege: a symlink, or a junction on Windows.
fn link_folder(link: &Path, target: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link.to_string_lossy().replace('/', "\\"))
            .arg(target.to_string_lossy().replace('/', "\\"))
            .output()
            .expect("cmd runs");
        assert!(
            made.status.success(),
            "mklink /J failed: {}{}",
            String::from_utf8_lossy(&made.stdout),
            String::from_utf8_lossy(&made.stderr)
        );
    }
}

const TIDY: &str = "---\r\nname: tidy\r\n# note\r\ndescription: Old\r\nlicense: MIT\r\nmetadata:\r\n  description: nested stays\r\nallowed-tools:\r\n  - Read\r\n  - Write\r\n---\r\nBody one\r\nBody two\r\n";

#[test]
fn the_form_makes_a_skill_md_that_the_list_and_read_skill_read_back() {
    let rig = rig();
    let saved = rig
        .skills
        .create(
            "tidy",
            form(json!({
                "description": "Tidies: imports and spacing",
                "instructions": "Sort imports.\r\n\r\nRemove blank lines.\n",
                "modelInvocable": false,
                "argumentHint": "[file]",
                "allowedTools": ["Bash(git status:*)", "Read", "Read"],
            })),
        )
        .unwrap();
    assert_eq!(
        rig.text("tidy"),
        "---\nname: tidy\ndescription: 'Tidies: imports and spacing'\ndisable-model-invocation: true\nargument-hint: '[file]'\nallowed-tools: Bash(git status:*), Read\n---\n\nSort imports.\n\nRemove blank lines.\n"
    );
    let skill = &saved["skill"];
    assert_eq!(skill["name"], "tidy");
    assert_eq!(skill["description"], "Tidies: imports and spacing");
    assert_eq!(
        skill["instructions"],
        "Sort imports.\n\nRemove blank lines."
    );
    assert_eq!(skill["modelInvocable"], false);
    assert_eq!(skill["userInvocable"], true);
    assert_eq!(skill["argumentHint"], "[file]");
    assert_eq!(skill["allowedTools"], json!(["Bash(git status:*)", "Read"]));
    assert_eq!(skill["source"], "user");
    assert_eq!(skill["editable"], true);
    assert_eq!(skill["sha256"], rig.sha("tidy"));
    assert_eq!(skill["text"], rig.text("tidy"));
    assert_eq!(skill["files"], json!([]));
    assert_eq!(
        skill["limits"],
        json!({"files":64,"depth":4,"fileBytes":MAX_BUNDLE_FILE,"skillBytes":MAX_SKILL_FILE})
    );
    assert_eq!(saved["replaces"], Value::Null);
    let row = saved["skills"]["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "tidy")
        .unwrap();
    assert_eq!(row["source"], "user");
    assert_eq!(row["overBudget"], false);
    assert_eq!(saved["skills"]["budget"]["max"], MAX_SKILL_PROMPT);

    // Entries that are not plain YAML are written as a list each reader reads the same.
    rig.skills
        .create(
            "quoted",
            form(json!({"description":"d","instructions":"x","allowedTools":["Read #1", "Write"]})),
        )
        .unwrap();
    assert!(rig
        .text("quoted")
        .contains("allowed-tools: ['Read #1', 'Write']\n"));
    let error = rig
        .skills
        .create(
            "both",
            form(json!({"description":"d","instructions":"x","allowedTools":["it's: \"x\" here"]})),
        )
        .unwrap_err();
    assert!(error.starts_with("[field allowedTools] "), "{error}");
}

#[test]
fn a_save_changes_only_its_own_keys_and_keeps_the_rest_of_the_file() {
    let rig = rig();
    rig.put("tidy", FILE_NAME, TIDY.as_bytes());
    let fields =
        json!({"description":"New","instructions":"Body one\nBody two","allowedTools":["Read"]});
    rig.skills
        .update("tidy", None, &rig.sha("tidy"), form(fields.clone()))
        .unwrap();
    assert_eq!(
        rig.text("tidy"),
        "---\r\nname: tidy\r\n# note\r\ndescription: New\r\nlicense: MIT\r\nmetadata:\r\n  description: nested stays\r\nallowed-tools: Read\r\n---\r\nBody one\r\nBody two\r\n"
    );
    let before = rig.text("tidy");
    rig.skills
        .update("tidy", None, &rig.sha("tidy"), form(fields))
        .unwrap();
    assert_eq!(rig.text("tidy"), before);
    rig.skills
        .update(
            "tidy",
            None,
            &rig.sha("tidy"),
            form(json!({"description":"New","instructions":"Other\nbody","allowedTools":["Read"],"userInvocable":false})),
        )
        .unwrap();
    assert_eq!(
        rig.text("tidy"),
        "---\r\nname: tidy\r\n# note\r\ndescription: New\r\nlicense: MIT\r\nmetadata:\r\n  description: nested stays\r\nallowed-tools: Read\r\nuser-invocable: false\r\n---\r\n\r\nOther\r\nbody\r\n"
    );
}

#[test]
fn a_save_that_would_not_load_or_read_back_is_refused_and_writes_nothing() {
    let refused = |payload: Value, field: &str| {
        let error = content(&payload).unwrap_err();
        assert!(error.starts_with(&format!("[field {field}] ")), "{error}");
    };
    refused(
        json!({"description":"'quoted'","instructions":"x"}),
        "description",
    );
    refused(json!({"description":"","instructions":"x"}), "description");
    refused(json!({"description":"d","instructions":""}), "instructions");
    refused(
        json!({"description":"d","instructions":"x","modelInvocable":false,"userInvocable":false}),
        "invocation",
    );
    refused(
        json!({"description":"d","instructions":"x","argumentHint":"a\nb"}),
        "argumentHint",
    );
    refused(
        json!({"description":"d","instructions":"x","argumentHint":"a".repeat(201)}),
        "argumentHint",
    );
    refused(
        json!({"description":"d","instructions":"x","allowedTools":"Read"}),
        "allowedTools",
    );
    refused(
        json!({"description":"d","instructions":"x","userInvocable":"no"}),
        "userInvocable",
    );

    let rig = rig();
    let raw = |text: &str| rig.skills.create("raw", Content::Raw(text.into()));
    let error = raw("---\nname: other\ndescription: d\n---\nbody").unwrap_err();
    assert!(
        error.starts_with("[field name] The frontmatter's name must be the folder's name"),
        "{error}"
    );
    for (text, reason) in [
        ("no frontmatter", "it must start with a --- line"),
        ("---\nname: raw\n---\nbody", "it needs a description"),
        ("---\ndescription: d\n---\nbody", "it needs a name"),
        (
            "---\nname: raw\ndescription: d\ndisable-model-invocation: maybe\n---\nb",
            "disable-model-invocation must be true or false",
        ),
    ] {
        let error = raw(text).unwrap_err();
        assert!(error.starts_with("The file would not load: "), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    // The list reads the first 8 KiB: a key after them is one it does not see.
    let long = "x".repeat(MAX_SKILL_HEADER);
    for late in [
        format!("---\nname: raw\ndescription: d\n# {long}\nuser-invocable: false\n---\nbody"),
        format!("---\nname: raw\n# {long}\ndescription: d\n---\nbody"),
    ] {
        let error = raw(&late).unwrap_err();
        assert!(error.contains("within the first 8 KiB"), "{error}");
    }
    let large = format!(
        "---\nname: raw\ndescription: d\n---\n{}",
        "x".repeat(MAX_SKILL_FILE)
    );
    assert!(raw(&large)
        .unwrap_err()
        .starts_with("[field instructions] SKILL.md can be at most 48 KiB"));
    assert!(raw("---\nname: raw\ndescription: d\nuser-invocable: false\ndisable-model-invocation: true\n---\nb")
        .unwrap_err()
        .starts_with("[field invocation] "));
    assert!(rig
        .skills
        .create(
            "bad name",
            form(json!({"description":"d","instructions":"x"}))
        )
        .unwrap_err()
        .starts_with("[field name] "));
    assert!(rig.folders().is_empty());

    // An update that would not load leaves the file as it was.
    rig.create("kept");
    let before = rig.text("kept");
    let error = rig
        .skills
        .update(
            "kept",
            None,
            &rig.sha("kept"),
            Content::Raw("---\nname: kept\n---\nb".into()),
        )
        .unwrap_err();
    assert!(error.contains("it needs a description"), "{error}");
    assert_eq!(rig.text("kept"), before);
}

#[test]
fn a_skill_md_changed_outside_the_app_is_not_overwritten_or_deleted() {
    let rig = rig();
    rig.create("tidy");
    let loaded = rig.sha("tidy");
    rig.put(
        "tidy",
        FILE_NAME,
        b"---\nname: tidy\ndescription: theirs\n---\nTheirs.\n",
    );
    let error = rig
        .skills
        .update(
            "tidy",
            None,
            &loaded,
            form(json!({"description":"mine","instructions":"Mine."})),
        )
        .unwrap_err();
    assert_eq!(error, frontmatter::stale("skill's SKILL.md"));
    assert_eq!(rig.skills.delete("tidy", Some(&loaded)).unwrap_err(), error);
    assert!(rig.text("tidy").contains("theirs"));
    rig.skills.delete("tidy", Some(&rig.sha("tidy"))).unwrap();
    assert!(rig.folders().is_empty());
}

#[test]
fn a_rename_moves_the_folder_with_its_files_and_keeps_it_off() {
    let rig = rig();
    rig.create("tidy");
    rig.create("other");
    rig.put("tidy", "references/api.md", b"API");
    rig.skills.set_enabled("tidy", false).unwrap();
    let fields = json!({"description":"Tidies","instructions":"Tidy it."});
    let saved = rig
        .skills
        .update("tidy", Some("neat"), &rig.sha("tidy"), form(fields.clone()))
        .unwrap();
    assert_eq!(saved["renamed"], json!({"from":"tidy","to":"neat"}));
    assert_eq!(saved["skill"]["name"], "neat");
    assert_eq!(saved["skill"]["enabled"], false);
    assert_eq!(paths_of(&saved["skill"]), ["references/api.md"]);
    assert!(rig.text("neat").starts_with("---\nname: neat\n"));
    assert_eq!(rig.folders(), ["neat", "other"]);

    for taken in ["other", "OTHER"] {
        let error = rig
            .skills
            .update("neat", Some(taken), &rig.sha("neat"), form(fields.clone()))
            .unwrap_err();
        assert!(
            error.starts_with("[field name] You already have a skill named"),
            "{error}"
        );
    }
    assert_eq!(rig.folders(), ["neat", "other"]);
    assert!(rig.text("neat").starts_with("---\nname: neat\n"));
}

#[test]
fn the_apps_and_a_plugins_skills_are_read_only_and_a_copy_of_the_users_replaces_one() {
    let rig = rig();
    let name = "develop-with-subagents";
    let app = rig.skills.detail(name).unwrap();
    assert_eq!(app["source"], "app");
    assert_eq!(app["editable"], false);
    let text = app["text"].as_str().unwrap().to_owned();
    assert_eq!(app["sha256"], frontmatter::digest(text.as_bytes()));
    let error = rig
        .skills
        .update(
            name,
            None,
            app["sha256"].as_str().unwrap(),
            Content::Raw(text.clone()),
        )
        .unwrap_err();
    assert!(error.contains("comes with the app"), "{error}");
    assert!(rig
        .skills
        .delete(name, None)
        .unwrap_err()
        .starts_with("Only your own skills"));
    let error = rig
        .skills
        .update_file(name, "references/x.md", None, Some("x".into()), None)
        .unwrap_err();
    assert!(error.contains("comes with the app"), "{error}");

    let saved = rig.skills.create(name, Content::Raw(text)).unwrap();
    assert_eq!(saved["replaces"], json!({"source":"app"}));
    assert_eq!(saved["skill"]["source"], "user");
    let deleted = rig.skills.delete(name, Some(&rig.sha(name))).unwrap();
    assert_eq!(deleted["restored"], json!({"source":"app"}));
    assert_eq!(rig.skills.detail(name).unwrap()["source"], "app");

    // A plugin's.
    let source = rig.download(
        "sample",
        &[
            (
                "plugin.json",
                r#"{"name":"sample","version":"1.0.0","description":"d"}"#,
            ),
            (
                "skills/tidy/SKILL.md",
                "---\nname: tidy\ndescription: Tidies\n---\nTidy.",
            ),
            ("skills/tidy/references/api.md", "API"),
        ],
    );
    let paths = Paths::new(rig.home.path());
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
    let plugin = rig.skills.detail("sample-tidy").unwrap();
    assert_eq!(plugin["source"], "plugin");
    assert_eq!(plugin["plugin"], "sample");
    assert_eq!(paths_of(&plugin), ["references/api.md"]);
    assert_eq!(
        rig.skills
            .get_file("sample-tidy", "references/api.md")
            .unwrap()["content"],
        "API"
    );
    let error = rig
        .skills
        .update(
            "sample-tidy",
            None,
            plugin["sha256"].as_str().unwrap(),
            form(json!({"description":"d","instructions":"x"})),
        )
        .unwrap_err();
    assert!(error.contains("comes from the plugin sample"), "{error}");
    let copy = rig
        .skills
        .create(
            "sample-tidy",
            Content::Raw(
                plugin["text"]
                    .as_str()
                    .unwrap()
                    .replace("name: tidy", "name: sample-tidy"),
            ),
        )
        .unwrap();
    assert_eq!(
        copy["replaces"],
        json!({"source":"plugin","plugin":"sample"})
    );
}

#[test]
fn a_skills_own_files_keep_to_the_loaders_names_depth_and_size() {
    let rig = rig();
    rig.create("tidy");
    let save = |path: &str, text: &str, base: Option<&str>| {
        rig.skills
            .update_file("tidy", path, None, Some(text.into()), base)
    };
    let saved = save("references/api.md", "API", None).unwrap();
    assert_eq!(
        saved["file"],
        json!({"path":"references/api.md","sha256":frontmatter::digest(b"API")})
    );
    assert_eq!(
        saved["skill"]["files"],
        json!([{"path":"references/api.md","bytes":3,"text":true,"tooLarge":false,"sha256":frontmatter::digest(b"API")}])
    );
    save("references/a/b/c/deep.md", "deep", None).unwrap();
    save("scripts/run.sh", "echo", None).unwrap();
    for path in [
        "notes.md",
        "SKILL.md",
        "references",
        "references/",
        "references/../escape.md",
        "references/.hidden",
        "references/a b.md",
        "references/a/b/c/d/too-deep.md",
        "references\\win.md",
    ] {
        let error = save(path, "x", None).unwrap_err();
        assert!(error.starts_with("[field path] "), "{path}: {error}");
    }
    assert!(
        file_content(&json!({"content":"x".repeat(MAX_BUNDLE_FILE + 1)}))
            .unwrap_err()
            .starts_with("[field content] ")
    );

    // Replacing text needs the digest of what the editor loaded; creating one takes none.
    assert_eq!(
        save("references/api.md", "v2", None).unwrap_err(),
        frontmatter::stale("file")
    );
    assert_eq!(
        save("references/api.md", "v2", Some("0")).unwrap_err(),
        frontmatter::stale("file")
    );
    assert_eq!(
        save("references/new.md", "n", Some("0")).unwrap_err(),
        frontmatter::stale("file")
    );
    save(
        "references/api.md",
        "v2",
        Some(&frontmatter::digest(b"API")),
    )
    .unwrap();
    let read = rig.skills.get_file("tidy", "references/api.md").unwrap();
    assert_eq!(
        read,
        json!({"name":"tidy","path":"references/api.md","content":"v2","sha256":frontmatter::digest(b"v2"),"bytes":2})
    );
    assert_eq!(
        rig.skills
            .get_file("tidy", "references/none.md")
            .unwrap_err(),
        "That file could not be read."
    );

    // A move keeps the bytes, takes its folders along, and never lands on a file.
    let moved = rig
        .skills
        .update_file(
            "tidy",
            "references/a/b/c/deep.md",
            Some("references/deep.md"),
            None,
            None,
        )
        .unwrap();
    assert_eq!(moved["file"]["path"], "references/deep.md");
    assert!(!rig.skill("tidy").join("references/a").exists());
    let error = rig
        .skills
        .update_file(
            "tidy",
            "references/deep.md",
            Some("references/api.md"),
            None,
            None,
        )
        .unwrap_err();
    assert!(
        error.starts_with("[field path] references/api.md already exists"),
        "{error}"
    );
    let error = rig
        .skills
        .update_file(
            "tidy",
            "references/gone.md",
            Some("references/x.md"),
            None,
            None,
        )
        .unwrap_err();
    assert_eq!(error, "That skill has no such file");
    // A move with new text checks the digest.
    assert_eq!(
        rig.skills
            .update_file(
                "tidy",
                "scripts/run.sh",
                Some("scripts/go.sh"),
                Some("echo 2".into()),
                None
            )
            .unwrap_err(),
        frontmatter::stale("file")
    );
    rig.skills
        .update_file(
            "tidy",
            "scripts/run.sh",
            Some("scripts/tools/go.sh"),
            Some("echo 2".into()),
            Some(&frontmatter::digest(b"echo")),
        )
        .unwrap();
    assert_eq!(
        rig.skills.get_file("tidy", "scripts/tools/go.sh").unwrap()["content"],
        "echo 2"
    );
    assert!(!rig.skill("tidy").join("scripts/run.sh").exists());

    // A delete checks the digest it is sent and takes the folders it empties.
    assert_eq!(
        rig.skills
            .delete_file("tidy", "scripts/tools/go.sh", Some("0"))
            .unwrap_err(),
        frontmatter::stale("file")
    );
    let deleted = rig
        .skills
        .delete_file(
            "tidy",
            "scripts/tools/go.sh",
            Some(&frontmatter::digest(b"echo 2")),
        )
        .unwrap();
    assert_eq!(
        paths_of(&deleted["skill"]),
        ["references/api.md", "references/deep.md"]
    );
    assert!(!rig.skill("tidy").join("scripts").exists());
    assert!(rig
        .skills
        .update_file("tidy", "references/api.md", None, None, None)
        .is_err());
}

#[test]
fn a_binary_or_large_file_is_listed_but_never_opened_as_text() {
    let rig = rig();
    rig.create("tidy");
    rig.put("tidy", "references/logo.png", &[0x89, 0xff, 0x00, 0xfe]);
    rig.put(
        "tidy",
        "references/big.txt",
        "x".repeat(MAX_BUNDLE_FILE + 1).as_bytes(),
    );
    let detail = rig.skills.detail("tidy").unwrap();
    let files = detail["files"].as_array().unwrap();
    assert_eq!(
        files[0],
        json!({"path":"references/big.txt","bytes":MAX_BUNDLE_FILE + 1,"text":false,"tooLarge":true,"sha256":null})
    );
    assert_eq!(
        files[1],
        json!({"path":"references/logo.png","bytes":4,"text":false,"tooLarge":false,"sha256":frontmatter::digest(&[0x89, 0xff, 0x00, 0xfe])})
    );
    assert_eq!(
        rig.skills
            .get_file("tidy", "references/logo.png")
            .unwrap_err(),
        "That file is not text, so the app does not open it."
    );
    assert!(rig
        .skills
        .get_file("tidy", "references/big.txt")
        .unwrap_err()
        .contains("larger than 128 KiB"));
    // It can still be moved and deleted.
    rig.skills
        .update_file(
            "tidy",
            "references/logo.png",
            Some("references/img/logo.png"),
            None,
            None,
        )
        .unwrap();
    assert_eq!(
        std::fs::read(rig.skill("tidy").join("references/img/logo.png")).unwrap(),
        [0x89, 0xff, 0x00, 0xfe]
    );
    rig.skills
        .delete_file("tidy", "references/big.txt", None)
        .unwrap();
    rig.skills
        .delete_file("tidy", "references/img/logo.png", None)
        .unwrap();
    assert!(!rig.skill("tidy").join("references").exists());
}

#[test]
fn a_skill_has_at_most_its_number_of_files() {
    let rig = rig();
    rig.create("tidy");
    for index in 0..MAX_BUNDLE_FILES {
        rig.put("tidy", &format!("references/f{index:02}.md"), b"x");
    }
    let error = rig
        .skills
        .update_file("tidy", "scripts/one-more.sh", None, Some("x".into()), None)
        .unwrap_err();
    assert_eq!(error, "[field path] A skill has at most 64 files.");
    // Replacing one that is there is not one more.
    rig.skills
        .update_file(
            "tidy",
            "references/f00.md",
            None,
            Some("y".into()),
            Some(&frontmatter::digest(b"x")),
        )
        .unwrap();
    let extra = rig.download("extra", &[("more.md", "more")]);
    let added = rig
        .skills
        .add_files("tidy", "scripts", &[extra.join("more.md")])
        .unwrap();
    assert_eq!(added["added"], json!([]));
    assert_eq!(
        added["skipped"],
        json!([{"name":"more.md","reason":"limit"}])
    );
}

#[test]
fn no_write_goes_through_a_link() {
    let rig = rig();
    rig.create("tidy");
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.md"), "secret").unwrap();
    std::fs::create_dir_all(rig.skill("tidy").join("references")).unwrap();
    link_folder(&rig.skill("tidy").join("references/linked"), outside.path());
    for result in [
        rig.skills.update_file(
            "tidy",
            "references/linked/new.md",
            None,
            Some("x".into()),
            None,
        ),
        rig.skills.update_file(
            "tidy",
            "references/linked/secret.md",
            None,
            Some("x".into()),
            Some(&frontmatter::digest(b"secret")),
        ),
        rig.skills
            .delete_file("tidy", "references/linked/secret.md", None)
            .map(|_| json!({})),
        rig.skills.get_file("tidy", "references/linked/secret.md"),
        rig.skills.add_files(
            "tidy",
            "references/linked",
            &[outside.path().join("secret.md")],
        ),
    ] {
        assert!(result.unwrap_err().contains("link"));
    }
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 1);
    assert_eq!(
        std::fs::read_to_string(outside.path().join("secret.md")).unwrap(),
        "secret"
    );
    assert!(
        rig.skills.detail("tidy").unwrap()["linksSkipped"]
            .as_u64()
            .unwrap()
            >= 1
    );

    // A skill folder that is a link is not written either.
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::write(
        elsewhere.path().join(FILE_NAME),
        "---\nname: linked\ndescription: d\n---\nb",
    )
    .unwrap();
    link_folder(&rig.skill("linked"), elsewhere.path());
    let base = frontmatter::digest(b"---\nname: linked\ndescription: d\n---\nb");
    let error = rig
        .skills
        .update(
            "linked",
            None,
            &base,
            form(json!({"description":"x","instructions":"x"})),
        )
        .unwrap_err();
    assert!(
        error.contains("link") || error == "Unknown skill",
        "{error}"
    );
    assert_eq!(
        std::fs::read_to_string(elsewhere.path().join(FILE_NAME)).unwrap(),
        "---\nname: linked\ndescription: d\n---\nb"
    );
}

#[test]
fn add_files_copies_what_the_loader_offers_and_names_the_rest() {
    let rig = rig();
    rig.create("tidy");
    let big = "x".repeat(MAX_BUNDLE_FILE + 1);
    let picked = rig.download(
        "picked",
        &[
            ("notes.md", "notes"),
            ("bad name.md", "x"),
            ("big.bin", big.as_str()),
        ],
    );
    let sources = ["notes.md", "bad name.md", "big.bin"].map(|name| picked.join(name));
    let added = rig
        .skills
        .add_files("tidy", "references/docs", &sources)
        .unwrap();
    assert_eq!(added["status"], "ok");
    assert_eq!(added["added"], json!(["references/docs/notes.md"]));
    assert_eq!(
        added["skipped"],
        json!([{"name":"bad name.md","reason":"name"},{"name":"big.bin","reason":"too_large"}])
    );
    assert_eq!(paths_of(&added["skill"]), ["references/docs/notes.md"]);
    let again = rig
        .skills
        .add_files("tidy", "references/docs/", &sources[..1])
        .unwrap();
    assert_eq!(
        again["skipped"],
        json!([{"name":"notes.md","reason":"exists"}])
    );
    for folder in ["notes", "references/.git", "references/a/b/c/d"] {
        let error = rig
            .skills
            .add_files("tidy", folder, &sources[..1])
            .unwrap_err();
        assert!(error.starts_with("[field path] "), "{folder}: {error}");
    }
    assert!(rig.skills.add_files("nobody", "references", &[]).is_err());
}

#[test]
fn an_import_copies_the_skill_its_files_and_names_what_it_left_out() {
    let rig = rig();
    let big = "x".repeat(MAX_BUNDLE_FILE + 1);
    let source = rig.download(
        "my-skill",
        &[
            (
                FILE_NAME,
                "---\nname: release\ndescription: Releases\n---\nShip it.\n",
            ),
            ("README.md", "readme"),
            ("references/api.md", "API"),
            ("references/.hidden", "x"),
            ("references/a/b/c/file.md", "deep enough"),
            ("references/a/b/c/d/deeper.md", "too deep"),
            ("references/big.bin", big.as_str()),
            ("scripts/run.sh", "echo"),
        ],
    );
    let saved = rig.skills.import(&source).unwrap();
    assert_eq!(saved["status"], "ok");
    assert_eq!(saved["skill"]["name"], "release");
    assert_eq!(
        paths_of(&saved["skill"]),
        [
            "references/a/b/c/file.md",
            "references/api.md",
            "scripts/run.sh"
        ]
    );
    let mut skipped = saved["skipped"].as_array().unwrap().clone();
    skipped.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    assert_eq!(
        skipped,
        [
            json!({"path":"README.md","reason":"not_copied"}),
            json!({"path":"references/.hidden","reason":"name"}),
            json!({"path":"references/a/b/c/d","reason":"depth"}),
            json!({"path":"references/big.bin","reason":"too_large"}),
        ]
    );
    assert_eq!(
        rig.text("release"),
        "---\nname: release\ndescription: Releases\n---\nShip it.\n"
    );
    assert_eq!(
        rig.skills.import(&source).unwrap_err(),
        "You already have a skill named \"release\"."
    );

    let error = rig
        .skills
        .import(&rig.download(
            "bad",
            &[(FILE_NAME, "---\nname: bad name\ndescription: d\n---\nb")],
        ))
        .unwrap_err();
    assert!(error.contains("is not usable as a folder name"), "{error}");
    let error = rig
        .skills
        .import(&rig.download("broken", &[(FILE_NAME, "---\nname: broken\n---\nb")]))
        .unwrap_err();
    assert_eq!(error, "The file would not load: it needs a description.");
    assert_eq!(
        rig.skills.import(&rig.download("empty", &[])).unwrap_err(),
        "The folder has no SKILL.md."
    );
    let many = rig.download(
        "many",
        &[(FILE_NAME, "---\nname: many\ndescription: d\n---\nb")],
    );
    for index in 0..=MAX_BUNDLE_FILES {
        std::fs::create_dir_all(many.join("references")).unwrap();
        std::fs::write(many.join(format!("references/f{index:02}.md")), "x").unwrap();
    }
    assert!(rig
        .skills
        .import(&many)
        .unwrap_err()
        .contains("more than 64 files"));
    let linked = rig.download(
        "linked",
        &[(FILE_NAME, "---\nname: linked\ndescription: d\n---\nb")],
    );
    std::fs::create_dir_all(linked.join("references")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    link_folder(&linked.join("references/out"), outside.path());
    assert!(rig
        .skills
        .import(&linked)
        .unwrap_err()
        .contains("holds a link"));
    // The app's name may be imported, and then replaces the app's skill.
    let app = rig.download(
        "app-copy",
        &[(
            FILE_NAME,
            "---\nname: develop-with-subagents\ndescription: Mine\n---\nb",
        )],
    );
    assert_eq!(
        rig.skills.import(&app).unwrap()["replaces"],
        json!({"source":"app"})
    );
    assert_eq!(rig.folders(), ["develop-with-subagents", "release"]);
    // Nothing is left half-built beside the skills.
    assert!(std::fs::read_dir(rig.data_dir())
        .unwrap()
        .filter_map(Result::ok)
        .all(|entry| !entry
            .file_name()
            .to_string_lossy()
            .starts_with(".skill-import-")));
}
