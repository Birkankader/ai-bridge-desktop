//! The CLI registry with real processes: identity from the live command line, the owner check,
//! killing an orphan, and the startup sweep. Port of the real-process suites of
//! `cli-registry.test.ts` (the POSIX and the win32 one are the same tests here: the fake CLI
//! carries `--session-id <id>` in its command line on both).
//!
//! A pid alone is not an identity. A registered pid whose command line lost the session id was
//! reused by someone else, and nothing may be killed on its account.

mod cli_support;

use ai_bridge_core::cli::registry::registry_dir;
use ai_bridge_core::cli::{CliChild, CliRegistry, SpawnSpec};
use cli_support::*;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

struct World {
    scratch: Scratch,
    registry: CliRegistry,
}

fn world() -> World {
    let scratch = Scratch::new();
    let registry = CliRegistry::new(registry_dir(&scratch.join(".ai-bridge")));
    World { scratch, registry }
}

impl World {
    /// A CLI stand-in whose command line carries `--session-id <marker>`, the way the real chat
    /// spawn carries it, staying alive until killed.
    fn cli(&self, marker: &str) -> CliChild {
        let scenario = self
            .scratch
            .scenario(&format!("{marker}.jsonl"), &sleeping());
        CliChild::spawn(
            SpawnSpec::new(FAKE_CLAUDE, strings(&["--session-id", marker, "-p"]))
                .env(self.scratch.fake_env(Some(&scenario))),
        )
        .expect("the fake CLI starts")
    }

    /// A process that is not a CLI, to play the app that owns one.
    fn owner(&self) -> CliChild {
        CliChild::spawn(
            SpawnSpec::new(FAKE_CLAUDE, strings(&["--fake-sleeper", "600000"])).env(process_env()),
        )
        .expect("the owner starts")
    }

    /// A pid that has just ended.
    async fn dead_pid(&self) -> u32 {
        let child = CliChild::spawn(
            SpawnSpec::new(FAKE_CLAUDE, strings(&["--version"])).env(process_env()),
        )
        .unwrap();
        let pid = child.pid();
        child.wait().await;
        wait_until_gone(pid);
        pid
    }

    fn tamper_owner(&self, pid: u32, owner_pid: u32, argv1: &str) {
        let path = self.registry.dir().join(format!("{pid}.json"));
        let mut entry: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        entry["owner"] = json!({ "pid": owner_pid, "argv1": argv1 });
        std::fs::write(path, entry.to_string()).unwrap();
    }

    fn entry_exists(&self, pid: u32) -> bool {
        self.registry.dir().join(format!("{pid}.json")).exists()
    }
}

#[tokio::test]
async fn finds_a_live_orphan_with_a_dead_owner_for_its_session() {
    let world = world();
    let cli = world.cli("sess-orphan");
    world
        .registry
        .register(cli.pid(), "sess-orphan", "/tmp/proj");
    world.tamper_owner(cli.pid(), world.dead_pid().await, "fake-claude");

    let conflict = world
        .registry
        .find_live_cli_for_session("sess-orphan")
        .await
        .expect("a conflict");
    assert_eq!(conflict.entry.pid, cli.pid());
    assert!(!conflict.owner_alive);
}

#[tokio::test]
async fn reports_the_owner_alive_for_an_entry_owned_by_a_live_process() {
    let world = world();
    let cli = world.cli("sess-owned");
    let owner = world.owner();
    world
        .registry
        .register(cli.pid(), "sess-owned", "/tmp/proj");
    world.tamper_owner(cli.pid(), owner.pid(), "fake-claude");

    let conflict = world
        .registry
        .find_live_cli_for_session("sess-owned")
        .await
        .unwrap();
    assert!(conflict.owner_alive);
}

#[tokio::test]
async fn an_owner_whose_command_line_lost_its_name_is_a_reused_pid_not_an_owner() {
    let world = world();
    let cli = world.cli("sess-owner-check");
    let owner = world.owner();
    world
        .registry
        .register(cli.pid(), "sess-owner-check", "/tmp/proj");
    // The owner pid is alive, but nothing on its command line looks like the app that wrote it.
    world.tamper_owner(cli.pid(), owner.pid(), "a-program-that-is-not-running.exe");

    let conflict = world
        .registry
        .find_live_cli_for_session("sess-owner-check")
        .await
        .unwrap();
    assert!(!conflict.owner_alive);
}

#[tokio::test]
async fn our_own_record_is_stale_not_alive() {
    let world = world();
    let cli = world.cli("sess-own-record");
    // `register` writes this process as the owner: a record of an earlier run of the app.
    world
        .registry
        .register(cli.pid(), "sess-own-record", "/tmp/proj");
    let conflict = world
        .registry
        .find_live_cli_for_session("sess-own-record")
        .await
        .unwrap();
    assert!(!conflict.owner_alive);
}

#[tokio::test]
async fn treats_a_pid_whose_command_line_lost_the_session_id_as_dead_and_collects_the_entry() {
    let world = world();
    // The live process carries a DIFFERENT marker than the registered session.
    let cli = world.cli("some-other-marker");
    world
        .registry
        .register(cli.pid(), "sess-reused", "/tmp/proj");

    assert!(world
        .registry
        .find_live_cli_for_session("sess-reused")
        .await
        .is_none());
    assert!(!world.entry_exists(cli.pid()));
    assert!(is_alive(cli.pid()), "an unrelated process is never touched");
}

#[tokio::test]
async fn killing_a_registered_orphan_ends_its_tree_and_forgets_it() {
    let world = world();
    let cli = world.cli("sess-kill");
    world.registry.register(cli.pid(), "sess-kill", "/tmp/proj");
    world.tamper_owner(cli.pid(), world.dead_pid().await, "fake-claude");
    let entry = world
        .registry
        .find_live_cli_for_session("sess-kill")
        .await
        .unwrap()
        .entry;

    world
        .registry
        .kill_registered_cli(&entry, Duration::from_millis(500))
        .await
        .expect("the previous process ended");
    wait_until_gone(cli.pid());
    assert!(!world.entry_exists(cli.pid()));
}

#[tokio::test]
async fn the_sweep_kills_orphans_skips_live_owner_entries_and_collects_dead_ones() {
    let world = world();

    let orphan = world.cli("sess-sweep-orphan");
    world
        .registry
        .register(orphan.pid(), "sess-sweep-orphan", "/tmp/proj");
    world.tamper_owner(orphan.pid(), world.dead_pid().await, "fake-claude");

    let owned = world.cli("sess-sweep-owned");
    let owner = world.owner();
    world
        .registry
        .register(owned.pid(), "sess-sweep-owned", "/tmp/proj");
    world.tamper_owner(owned.pid(), owner.pid(), "fake-claude");

    let gone = world.cli("sess-sweep-dead");
    world
        .registry
        .register(gone.pid(), "sess-sweep-dead", "/tmp/proj");
    gone.kill_tree_force();
    gone.wait().await;
    wait_until_gone(gone.pid());

    // Containers on each entry, so the sweep's collection can be told apart from what it leaves
    // alone (#363).
    world
        .registry
        .record_containers(orphan.pid(), &["cafe1".into()]);
    world
        .registry
        .record_containers(owned.pid(), &["cafe2".into()]);
    world
        .registry
        .record_containers(gone.pid(), &["cafe3".into()]);

    let result = world.registry.sweep_orphans().await;

    // The orphan's and the already-dead CLI's containers are collected; the one whose app is
    // still alive is NOT: that app will reclaim it itself, and its session may still use it.
    // (Entries are read in file-name order, so the order of the containers is not the test's business.)
    assert_eq!((result.killed, result.skipped), (1, 1));
    let mut containers = result.mcp_containers.clone();
    containers.sort();
    assert_eq!(containers, vec!["cafe1".to_owned(), "cafe3".to_owned()]);
    wait_until_gone(orphan.pid());
    assert!(is_alive(owned.pid()));
    assert!(!world.entry_exists(orphan.pid()));
    assert!(!world.entry_exists(gone.pid()));
    assert!(world.entry_exists(owned.pid()));
}

#[tokio::test]
async fn a_corrupt_entry_does_not_stop_the_sweep() {
    let world = world();
    let orphan = world.cli("sess-sweep-corrupt");
    world
        .registry
        .register(orphan.pid(), "sess-sweep-corrupt", "/tmp/proj");
    world.tamper_owner(orphan.pid(), world.dead_pid().await, "fake-claude");
    std::fs::write(world.registry.dir().join("12345.json"), "{ not json").unwrap();

    let result = world.registry.sweep_orphans().await;
    assert_eq!(result.killed, 1);
    wait_until_gone(orphan.pid());
    assert!(!Path::new(&world.registry.dir().join("12345.json")).exists());
}
