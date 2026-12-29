//! The shared services every handler reaches through its [`crate::Ctx`].

use crate::account_watch::AccountWatch;
use crate::annotations::ConversationAnnotationStore;
use crate::app_update::{AppUpdates, InstallGate, STARTUP_CHECK_DELAY};
use crate::background::BackgroundTasks;
use crate::chat::{ChatConfig, ChatDeps, ChatDriver};
use crate::cli::CliRuntime;
use crate::cli_update::CliUpdate;
use crate::connections::Connections;
use crate::host::Host;
use crate::mcp::McpServices;
use crate::paths::Paths;
use crate::protocol::{Envelope, MessageType};
use crate::rewind::RewindRuns;
use crate::router::Sink;
use crate::scheduled::Scheduler;
use crate::search::ConversationSearch;
use crate::sessions::{LiveSessions, SessionHistory};
use crate::settings::watcher::Publisher;
use crate::settings::{AppSettings, SettingsWatcher};
use crate::sysinfo::{OsProbes, SystemProbes};
use crate::tasks::keep_awake::KeepAwake;
use crate::tasks::runtime_tasks::{self, RuntimeTasks};
use crate::tasks::{RuntimeResourceSampler, WorkflowProgressTracker};
use crate::user_env::UserEnv;
use crate::workspaces::WorkspaceService;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// What the app tells the core about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    /// Reported as `pluginVersion` in `GET_VERSION` (the field name is the UI's contract).
    pub version: String,
    /// Shown on the "IDE / Browser" row of About when the window reports no user agent.
    pub client_info: String,
}

pub struct Services {
    pub paths: Paths,
    pub settings: Arc<AppSettings>,
    pub watcher: SettingsWatcher,
    pub host: Arc<dyn Host>,
    pub sink: Arc<dyn Sink>,
    pub connections: Arc<Connections>,
    /// The `claude` processes: locator, supervised spawn, registry, catalogue cache.
    pub cli: Arc<CliRuntime>,
    /// How About reads the OS line from the machine; tests replace it with canned output.
    pub os_probes: Arc<dyn OsProbes>,
    /// How a bug report is mailed (through Outlook); the test rig puts one in that only records.
    pub bug_report_mailer: Arc<dyn crate::bug_report::Mailer>,
    /// The sessions the app is running: records, subscribers, session-scoped pushes, the CLI slots.
    pub sessions: Arc<LiveSessions>,
    /// Parsed session histories, shared by the paged transcript loader and the prompt history.
    pub session_history: Arc<SessionHistory>,
    /// The task queue: how many turns run at once, who waits (`runtimeTasks()`), and its limit.
    pub tasks: Arc<RuntimeTasks>,
    /// Live progress of background tasks, pushed as `WORKFLOW_PROGRESS` to the session's windows.
    pub workflows: Arc<WorkflowProgressTracker>,
    /// CPU and memory of the app and of every running `claude`, on demand.
    pub resources: Arc<RuntimeResourceSampler>,
    /// The session driver: one `claude` per session, stream-json in and out (`claude-process.ts`).
    pub chat: Arc<ChatDriver>,
    pub native: Arc<crate::native::NativeRuntime>,
    /// The messages waiting in the built-in chats' queues, kept in each chat's `queue.json` and held
    /// after a restart (`native/queue_file.rs`).
    pub native_queue: Arc<crate::native::queue_file::QueueKeeper>,
    pub engine: Arc<crate::engine::Engine>,
    /// The "send later" reservations and their timers (`scheduled-messages.ts`).
    pub scheduled: Arc<Scheduler>,
    /// The editors and terminals the app can open, the OS sounds and the `@` file index.
    pub apps: crate::apps::AppServices,
    /// MCP server management: the detail probe slots, the sign-in runs, the container reclaimer and the
    /// abort signal of each window.
    pub mcp: Arc<McpServices>,
    /// Updating the CLI the way it was installed, and the Fable availability probe.
    pub cli_update: Arc<CliUpdate>,
    /// The Windows user environment (`ANTHROPIC_*`) and the connection test. Its startup re-read is
    /// begun by [`UserEnv::refresh_at_startup`], which the app calls (tests never touch the registry).
    pub user_env: Arc<UserEnv>,
    /// Watches the CLI's config file for a login, logout or account switch (`CLI_ACCOUNT_CHANGED`).
    pub account_watch: AccountWatch,
    /// The harness installs in flight (`INSTALL_HARNESS`): a second click waits for the same run.
    pub harness_installer: Arc<crate::harness::locator::HarnessInstaller>,
    /// Conversation search: the index over the transcripts and each window's running search.
    pub conversation_search: Arc<ConversationSearch>,
    /// The user's bookmarks and notes on messages (`~/.ai-bridge/conversation-annotations.json`).
    pub annotations: ConversationAnnotationStore,
    /// Background tasks: live output watchers, released when their window goes away.
    pub background: Arc<BackgroundTasks>,
    /// The user's own terminals: one PTY per tab, owned by the window that opened it.
    pub terminals: Arc<crate::terminal::Terminals>,
    /// The browser preview of each chat window.
    pub previews: Arc<crate::preview::Previews>,
    /// Workspaces (`~/.ai-bridge/workspaces.json`): a main project plus linked projects, and which
    /// sessions belong to which. Every change is pushed to all windows as `WORKSPACES_UPDATED`.
    pub workspaces: Arc<WorkspaceService>,
    /// The Jira and Bitbucket Data Center connections (`~/.ai-bridge/atlassian.json`, tokens in the
    /// host's secret store).
    pub atlassian: Arc<crate::atlassian::Atlassian>,
    /// The changelogs of the followed projects (`~/.ai-bridge/changelog/`), and what is being
    /// written now.
    pub changelogs: Arc<crate::changelog::Changelogs>,
    /// What the user started from a Jira issue (`~/.ai-bridge/atlassian-work.json`).
    pub atlassian_work: Arc<crate::atlassian::work::Work>,
    /// The app's reviews of Bitbucket pull requests (`~/.ai-bridge/atlassian-reviews.json`) and
    /// which of them are waiting or running.
    pub atlassian_reviews: Arc<crate::atlassian::reviews::Reviews>,
    /// The app's explanations of Bitbucket pull requests (`~/.ai-bridge/atlassian-explanations/`)
    /// and which of them are being written.
    pub atlassian_explanations: Arc<crate::atlassian::explanations::Explanations>,
    /// The explanations of changes that have no pull request (`~/.ai-bridge/change-explanations/`)
    /// and which of them are being written.
    pub change_explanations: Arc<crate::atlassian::explanations::Explanations>,
    /// Voice control: the open session, the user's choices and the local speech engine.
    pub voice_control: Arc<crate::voice_control::VoiceControl>,
    /// Updating AI Bridge itself: the check, the announcement to the windows and the install.
    pub app_updates: Arc<AppUpdates>,
    /// Up from the last look for running work of an app update until the installer takes over (or
    /// the install is given up): no turn, CLI update, harness install, MCP sign-in, rewind or
    /// scheduled delivery starts meanwhile. The services that start work hold the same flag; see
    /// [`crate::app_update::InstallGate`].
    pub install_gate: InstallGate,
    /// The file rewinds in flight (`REWIND_CODE`): an app update waits for them, because the
    /// installer would leave the project's files half rewound.
    pub rewinds: RewindRuns,
    /// Access from another device: off until the user turns it on (`~/.ai-bridge/remote-access.json`).
    pub remote: Arc<crate::remote::RemoteAccess>,
    /// The office: who of the office's AI Bridge users is at their desk, and the token leaderboard
    /// (`~/.ai-bridge/office.json`; docs/desktop/OFFICE.md).
    pub office: Arc<crate::office::Office>,
    /// Mail: the user's Outlook inbox read and summed up for them (`~/.ai-bridge/mail.json`), off
    /// until they turn it on.
    pub mail: Arc<crate::mail::Mail>,
    pub app: AppInfo,
    /// The projects each window asked about, so their settings stay watched exactly as long as a
    /// window needs them.
    project_watches: Arc<Mutex<HashMap<String, HashSet<String>>>>,
    /// Called first thing in [`Services::restart_core`]: a test makes it panic there, which is
    /// where the install's task is when a step of the restart fails.
    #[cfg(test)]
    pub(crate) restart_core_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// How long after the start unfinished goals go on.
const GOAL_RESUME_DELAY: std::time::Duration = std::time::Duration::from_secs(5);

impl Services {
    /// Must be called inside a Tokio runtime: the settings watcher spawns onto it.
    pub fn new(paths: Paths, host: Arc<dyn Host>, sink: Arc<dyn Sink>, app: AppInfo) -> Arc<Self> {
        Self::with_chat_config(paths, host, sink, app, ChatConfig::default())
    }

    /// [`Services::new`] with the session driver's timings replaced (tests shorten them).
    pub fn with_chat_config(
        paths: Paths,
        host: Arc<dyn Host>,
        sink: Arc<dyn Sink>,
        app: AppInfo,
        chat_config: ChatConfig,
    ) -> Arc<Self> {
        Self::with_user_env(
            paths,
            host,
            sink,
            app,
            chat_config,
            Arc::new(UserEnv::native()),
        )
    }

    /// [`Services::with_chat_config`] over another user environment: a test that must not read the
    /// Windows registry (a restart of the core reads it again) gives one that is not there, or a
    /// store of its own.
    pub fn with_user_env(
        paths: Paths,
        host: Arc<dyn Host>,
        sink: Arc<dyn Sink>,
        app: AppInfo,
        chat_config: ChatConfig,
        user_env: Arc<UserEnv>,
    ) -> Arc<Self> {
        let settings = Arc::new(AppSettings::new(paths.clone()));
        // The queue's keeper of the machine's sleep, known once the queue exists below.
        let keep_awake: Arc<std::sync::OnceLock<Arc<KeepAwake>>> = Arc::default();
        let publish: Publisher = {
            let sink = Arc::clone(&sink);
            let keep_awake = Arc::clone(&keep_awake);
            Arc::new(move |kind, payload| {
                let sink = Arc::clone(&sink);
                // The global file changed (a save in Settings or an edit by hand): `keepAwake` and
                // `keepScreenAwake` take effect at once. A project's copy has `workingDir` and never
                // decides them.
                if kind == MessageType::SETTINGS_CHANGED && !payload.contains_key("workingDir") {
                    if let Some(keep_awake) = keep_awake.get() {
                        keep_awake.set_from_settings(payload.get("settings"));
                    }
                }
                Box::pin(async move {
                    if let Err(error) = sink.broadcast(Envelope::broadcast(kind, payload)) {
                        tracing::warn!(%error, "could not broadcast a settings change");
                    }
                })
            })
        };
        let watcher = SettingsWatcher::new(
            tokio::runtime::Handle::current(),
            Arc::clone(&settings),
            publish,
        );
        let connections = Arc::new(Connections::new());
        let cli = Arc::new(CliRuntime::new(paths.clone(), Arc::clone(&settings)));
        let sessions = LiveSessions::new(Arc::clone(&sink), Arc::clone(&connections));
        // The queue's change hook runs under the limiter's lock, so the keeper of the built-in
        // chats' queue files is only given a signal there; it asks the limiter itself, later.
        let queue_signal = Arc::new(crate::native::queue_file::QueueSignal::default());
        let broadcasting = RuntimeTasks::broadcasting(Arc::clone(&sink));
        let tasks = RuntimeTasks::new(runtime_tasks::settings_file(&paths.data_dir()), {
            let queue_signal = Arc::clone(&queue_signal);
            Arc::new(move |snapshot: &crate::tasks::RuntimeTaskSnapshot| {
                broadcasting(snapshot);
                queue_signal.changed();
            })
        });
        let _ = keep_awake.set(Arc::clone(tasks.keep_awake()));
        let native_queue = crate::native::queue_file::QueueKeeper::new(
            &paths,
            tasks.limiter().clone(),
            Arc::clone(&sessions),
            queue_signal,
        );
        {
            // `cleanupSession`: a session nobody watches any more loses its waiting turns and its
            // running one is marked stopping, just before its CLI is killed.
            let limiter = tasks.limiter().clone();
            sessions.on_cleanup(move |session_id| {
                limiter.cancel_session(session_id);
            });
            // A built-in chat's next message still waiting in the queue is kept with it: the
            // window that left was only watching.
            let limiter = tasks.limiter().clone();
            sessions.keep_while(move |session_id| limiter.has_task(session_id));
        }
        let scheduled = Scheduler::new(&paths.data_dir(), Arc::clone(&sessions));
        // The local timed retry after a usage limit (`registerAutoResumeHook`).
        crate::recovery::register_auto_resume_hook(&scheduled, &sessions);
        let workflows = Arc::new(WorkflowProgressTracker::for_sessions(Arc::clone(&sessions)));
        let resources = Arc::new(RuntimeResourceSampler::new(
            Arc::clone(&tasks),
            Arc::clone(&sessions),
            Arc::clone(&connections),
        ));
        let workspaces = Arc::new(WorkspaceService::new(&paths.data_dir(), Arc::clone(&sink)));
        let chat = ChatDriver::with_config(
            ChatDeps {
                paths: paths.clone(),
                settings: Arc::clone(&settings),
                cli: Arc::clone(&cli),
                sessions: Arc::clone(&sessions),
                sink: Arc::clone(&sink),
                host: Arc::clone(&host),
                tasks: Arc::clone(&tasks),
                workflows: Arc::clone(&workflows),
                scheduled: Arc::clone(&scheduled),
                workspaces: Arc::clone(&workspaces),
            },
            chat_config,
        );
        let cli_update = Arc::new(CliUpdate::new());
        let account_watch = AccountWatch::new();
        {
            // A login, logout or account switch changes what the CLI's catalogue holds (models,
            // commands) and whether the account may use Fable. Forget what was loaded under the old
            // account and tell the open windows, so each chat on screen loads its catalogue again.
            let (cli, cli_update, sink) =
                (Arc::clone(&cli), Arc::clone(&cli_update), Arc::clone(&sink));
            account_watch.on_changed(move || {
                cli.config_cache().forget();
                cli_update.invalidate_fable_probe();
                if let Err(error) = sink.broadcast(Envelope::broadcast(
                    MessageType::CLI_ACCOUNT_CHANGED,
                    Map::new(),
                )) {
                    tracing::warn!(%error, "could not broadcast the account change");
                }
            });
        }
        let conversation_search = ConversationSearch::new(&connections);
        let annotations = ConversationAnnotationStore::in_data_dir(&paths.data_dir());
        let remote = crate::remote::RemoteAccess::new(&paths, Arc::clone(&sink));
        // What the office server gave before; everything below asks for it as it is needed.
        crate::organization::received::load(&paths);
        let office = Arc::new(crate::office::Office::new(&paths, &app.version));
        let mail = Arc::new(crate::mail::Mail::new(
            &paths,
            Arc::new(crate::mail::outlook::OutlookInbox),
        ));
        let background = BackgroundTasks::new(Arc::clone(&sink), &connections);
        let terminals = Arc::new(crate::terminal::Terminals::new(Arc::clone(&sink)));
        {
            // A window that goes away takes its shells with it.
            let terminals = Arc::clone(&terminals);
            connections.on_disconnect(move |connection| terminals.close_connection(connection));
        }
        let previews = crate::preview::Previews::new(Arc::clone(&host), Arc::clone(&sink));
        {
            // A window that goes away takes its preview with it.
            let previews = Arc::clone(&previews);
            connections.on_disconnect(move |connection| previews.connection_gone(connection));
        }
        let project_watches: Arc<Mutex<HashMap<String, HashSet<String>>>> = Arc::default();
        {
            let watcher = watcher.clone();
            let project_watches = Arc::clone(&project_watches);
            connections.on_disconnect(move |connection| {
                let projects = project_watches
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(connection)
                    .unwrap_or_default();
                for project in projects {
                    watcher.unregister_project(&project);
                }
            });
        }
        let mcp = McpServices::new(&connections, Arc::clone(cli.mcp_reclaimer()));
        let install_gate = InstallGate::default();
        tasks.limiter().set_install_gate(&install_gate);
        scheduled.set_install_gate(&install_gate);
        cli_update.set_install_gate(&install_gate);
        mcp.login.set_install_gate(&install_gate);
        mcp.config_writes.set_install_gate(&install_gate);
        let harness_installer = Arc::new(crate::harness::locator::HarnessInstaller::new());
        harness_installer.set_install_gate(&install_gate);
        let rewinds = RewindRuns::new();
        rewinds.set_install_gate(&install_gate);
        let app_updates = Arc::new(AppUpdates::new(
            Arc::clone(&host),
            Arc::clone(&sink),
            Arc::clone(&settings),
        ));
        let native =
            crate::native::NativeRuntime::new(&paths, Arc::clone(&sessions), Arc::clone(&tasks));
        // Where a provider key can live is the host's answer, never a guess in the core.
        native.set_host(Arc::clone(&host));
        let voice_control = crate::voice_control::VoiceControl::new(
            &paths,
            Arc::clone(&host),
            Arc::clone(&sink),
            Arc::clone(&native),
            Arc::clone(&scheduled),
        );
        // A message whose turn's record waits for the disk stays in its queue file until it is saved.
        native.set_queue_keeper(&native_queue);
        native.config.set_credential_store(host.credential_store());
        // The key that signs the user's grants lives where the host keeps secrets.
        crate::native::grant_key::set_credential_store(&paths.data_dir(), host.credential_store());
        // The keys of the app's own plugins (Context7's) live there too.
        crate::native::pack::set_credential_store(&paths.data_dir(), host.credential_store());
        // The default plugin pack: what an enabled plugin still has to install (Serena) starts now,
        // in the background, so a chat never waits for it.
        crate::native::plugins::Plugins::at(&paths.data_dir()).prepare_runtimes(false);
        native
            .web_search
            .set_credential_store(host.credential_store());
        let atlassian = Arc::new(crate::atlassian::Atlassian::new(&paths));
        atlassian.set_credential_store(host.credential_store());
        let changelogs = Arc::new(crate::changelog::Changelogs::new(&paths));
        let atlassian_work = Arc::new(crate::atlassian::work::Work::new(&paths));
        let atlassian_reviews = Arc::new(crate::atlassian::reviews::Reviews::new(&paths));
        let atlassian_explanations =
            Arc::new(crate::atlassian::explanations::Explanations::new(&paths));
        let change_explanations = Arc::new(
            crate::atlassian::explanations::Explanations::of_changes(&paths),
        );
        native.set_atlassian(Arc::clone(&atlassian), Arc::clone(&atlassian_work));
        native
            .mcp
            .oauth
            .set_credential_store(host.credential_store());
        native.mcp.set_live(cli.live());
        native.mcp.operations.set_install_gate(&install_gate);
        let engine = crate::engine::Engine::new(
            Arc::clone(&chat),
            Arc::clone(&native),
            Arc::clone(&sessions),
        );
        Arc::new(Self {
            paths,
            settings,
            watcher,
            host,
            sink,
            connections,
            cli,
            os_probes: Arc::new(SystemProbes),
            bug_report_mailer: Arc::new(crate::bug_report::outlook::OutlookMailer),
            sessions,
            session_history: Arc::new(SessionHistory::new()),
            tasks,
            workflows,
            resources,
            chat,
            native,
            native_queue,
            engine,
            scheduled,
            apps: crate::apps::AppServices::native(),
            mcp,
            cli_update,
            user_env,
            account_watch,
            harness_installer,
            conversation_search,
            annotations,
            remote,
            background,
            terminals,
            previews,
            workspaces,
            atlassian,
            changelogs,
            atlassian_work,
            atlassian_reviews,
            atlassian_explanations,
            change_explanations,
            voice_control,
            app_updates,
            install_gate,
            rewinds,
            office,
            mail,
            app,
            project_watches,
            #[cfg(test)]
            restart_core_hook: Mutex::new(None),
        })
    }

    /// A built-in chat left alone for a while is summarized before its provider cache runs out; the
    /// folders and the update gate that needs are known here, not in the runtime. Called by
    /// [`Services::start`].
    pub(crate) fn set_idle_compactor(self: &Arc<Self>) {
        self.native
            .set_idle_compactor(Self::idle_compactor(Arc::downgrade(self)));
    }

    /// What the runtime calls when a chat has been idle long enough: the chat's folders, the update
    /// gate a summary holds, then a preview and its start, as `PREVIEW_COMPACTION` and
    /// `COMPACT_CONTEXT` do for the user. A chat that cannot be summarized now is left as it is.
    fn idle_compactor(services: std::sync::Weak<Self>) -> crate::native::IdleCompactor {
        Arc::new(move |cwd: String, session: String| {
            let services = services.clone();
            Box::pin(async move {
                let services = services.upgrade().ok_or("The app is closing")?;
                let roots = services.roots_of(&cwd, &session).await?;
                let update = services.rewinds.begin_owned().map_err(str::to_owned)?;
                let native = &services.native;
                let preview = native.compaction.preview(native, &cwd, &session, &roots)?;
                let Some(id) = preview["previewId"].as_str() else {
                    return Err(preview["reason"]
                        .as_str()
                        .unwrap_or("Nothing to summarize yet")
                        .to_owned());
                };
                native
                    .compaction
                    .start_idle(native, &cwd, &session, &roots, id, update)
                    .map(|_| ())
            })
        })
    }

    /// Watch a project's settings files on behalf of one window. A window counts once per
    /// project however often it asks, and its interest ends when it disconnects.
    ///
    /// A window that is not connected (it went away while its handler was running) registers
    /// nothing: nobody would ever release the watch. The check and the registration happen under
    /// the lock the disconnect hook takes, and the connection leaves the registry before the hook
    /// runs, so a watch is either released by the hook or never made.
    pub fn watch_project(&self, connection: &str, project_path: &str) {
        let mut watches = self
            .project_watches
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if !self.connections.contains(connection) {
            return;
        }
        let first = watches
            .entry(connection.to_owned())
            .or_default()
            .insert(project_path.to_owned());
        if first {
            self.watcher.register_project(project_path);
        }
    }

    /// Asks the host for the keys that open voice control, as the user set them. The app calls it
    /// once at its start.
    pub async fn apply_voice_shortcut(&self) -> Result<(), String> {
        let text = self.voice_control.store.config().shortcut;
        let shortcut = crate::voice_control::store::parse_shortcut(&text).ok();
        self.host
            .set_voice_control_shortcut(shortcut)
            .await
            .map_err(|error| error.to_string())
    }

    /// `connections.broadcastToAll(type, payload)`
    pub fn broadcast(&self, kind: MessageType, payload: Map<String, Value>) {
        if let Err(error) = self.sink.broadcast(Envelope::broadcast(kind, payload)) {
            tracing::warn!(%error, "could not broadcast a message");
        }
    }

    /// Start the file watchers that tell every window about settings changed outside the app.
    pub async fn start(self: &Arc<Self>) {
        self.set_idle_compactor();
        // Nothing listens unless the user left access from another device on.
        self.remote.restore(self.host.as_ref()).await;
        // The user's choices about sleep and the screen, before the first turn can start; later
        // changes come with `SETTINGS_CHANGED`.
        let settings = Value::Object(self.settings.read_file().await);
        self.tasks.keep_awake().set_from_settings(Some(&settings));
        // What the plugins' servers offer, before the first message to the built-in agent waits for
        // it. Only where that agent is set up and new chats use it.
        if matches!(settings["harness"].as_str(), None | Some("native"))
            && self.native.config.load().is_ok()
        {
            self.native.warm_app_servers();
        }
        self.watcher.start_global_watchers().await;
        // CLIs a crashed run left behind (the registry), before any chat can start.
        self.cli.start().await;
        {
            // Once per run: chats that were linked to a workspace but never sent leave the
            // workspaces file, and with them their hidden workspaces. It looks at the disk, so it
            // runs beside the start-up (spawned, not waited for) and not in front of the first
            // window.
            let services = Arc::clone(self);
            tokio::spawn(async move {
                crate::workspaces::tidy_at_start(&services).await;
            });
        }
        {
            // A built-in chat has no CLI whose start re-arms its "send later" reservations, and its
            // goal has nothing that picks it up again. A moment later, so a window can be there.
            let services = Arc::clone(self);
            tokio::spawn(async move {
                // The messages that waited when the app last ran become held, before any chat can
                // write its queue file.
                services.native_queue.ready().await;
                services.scheduled.restore_all_schedules().await;
                tokio::time::sleep(GOAL_RESUME_DELAY).await;
                services.resume_goals().await;
            });
        }
        // The user's open pull requests are reviewed by the app whether or not a window shows the
        // board (it asks nothing of Bitbucket while automatic review is off or not connected).
        tokio::spawn(crate::handlers::watch_pull_requests(Arc::clone(self)));
        // The changelog of each followed project gets an entry soon after a development lands on its
        // branch (nothing is read while no project is followed).
        tokio::spawn(crate::handlers::watch_changelogs(Arc::clone(self)));
        // The office: a presence every few seconds while it is on, nothing sent while it is off.
        tokio::spawn(crate::office::run(Arc::clone(self)));
        // The user's mail: read every few minutes while they have it on, nothing while it is off.
        tokio::spawn(crate::handlers::watch_mail(Arc::clone(self)));
        // The speech models of voice control, when they are not on this computer yet.
        self.voice_control.keep_speech();
        // The one automatic update check of this run (it does nothing when the setting is off or
        // the build has no update feed).
        self.app_updates.spawn_startup_check(STARTUP_CHECK_DELAY);
        // The automatic install: it installs that update once the app has been idle a while (it
        // does nothing when its setting is off or the build has no update feed).
        crate::app_update::auto::spawn(self, crate::app_update::auto::TICK);
    }

    /// The folders a chat works in: its project, and the linked ones of its workspace that are there.
    pub(crate) async fn roots_of(
        &self,
        cwd: &str,
        id: &str,
    ) -> Result<Vec<std::path::PathBuf>, String> {
        let mut roots = vec![std::path::PathBuf::from(cwd)];
        if let Some(workspace) = self.workspaces.snapshot().await.workspace_of_session(id) {
            roots.extend(
                workspace
                    .linked_projects
                    .into_iter()
                    .map(std::path::PathBuf::from)
                    // A linked folder that is gone for now stays stored and sits this turn out.
                    .filter(|path| path.is_dir()),
            );
        }
        crate::native::tools::paths::canonical_roots(&roots)
    }

    pub(crate) async fn resume_goals(&self) {
        for (cwd, session, mode) in self.native.goals_to_resume() {
            match self.roots_of(&cwd, &session).await {
                Ok(roots) => self.native.resume_goal(&cwd, &session, roots, mode),
                Err(error) => {
                    tracing::warn!(session, %error, "a goal could not go on after the app started");
                }
            }
        }
    }

    /// Stop background work (watchers). Call on exit.
    pub fn shutdown(&self) {
        // First: what still waits is written down before anything below ends a turn or cancels the
        // queue, and nothing is written after.
        self.native_queue.flush_and_close();
        self.engine.shutdown();
        // The user's own shells end with the app, like every `claude`.
        self.terminals.shutdown();
        self.watcher.stop_all();
        self.account_watch.stop_all();
        // A reservation that is not delivered now stays in its file and is armed again at the next
        // start of its session's CLI.
        self.scheduled.clear_all_timers();
        // Closing CLIs release their slots; never let that start queued work during shutdown.
        self.tasks.limiter().shutdown();
        // Every `claude` still running goes with the app, and so does every sign-in terminal.
        self.mcp.shutdown();
        self.cli.shutdown();
        // The empty config and hooks folder the git commands were pointed at.
        crate::vcs::safe_git::discard_shared_support();
    }

    /// `RESTART_BACKEND`: start everything the core runs afresh, without the app going away.
    ///
    /// Node exited with code 75 and its launcher started it again, which ended every CLI and
    /// forgot every timer, retry and queued turn. The app is the launcher here and stays, so the
    /// same is done inside it: no API-recovery retry or "send later" timer is left waiting, every
    /// session's turns are cancelled and its CLI is ended and gone, and the windows are told the
    /// streams that were running are over. A session keeps its record and its windows; its next
    /// message starts a new CLI with `--resume`, under the settings and environment of that
    /// moment - which is what a restart is asked for.
    ///
    /// ([`Services::shutdown_all`] would do the job for good: it closes the queue and the registry
    /// for the rest of the run.) A reservation stays in its file and is armed again at the next
    /// start of its session's CLI.
    pub async fn restart_core(&self) {
        // The cancellations below must not erase what waits in a built-in chat's queue: it becomes
        // held, to be sent only when the user chooses.
        self.native_queue.hold_all();
        self.engine.shutdown();
        #[cfg(test)]
        {
            let hook = self
                .restart_core_hook
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(hook) = hook {
                hook();
            }
        }
        // The CLIs the next messages start get the Windows user environment as it is now (an
        // `ANTHROPIC_BASE_URL` edited in the system settings): Node's restart ran
        // `refreshAtStartup` again. Every launch waits for the re-read at the launch gate.
        self.user_env.refresh_at_startup();
        self.chat.cancel_all_recoveries();
        self.scheduled.clear_all_timers();
        // A start of a CLI that is under way (waiting for the gate above, or reading settings)
        // must not spawn after this.
        self.chat.cancel_pending_starts();
        // Every session the core knows, not only the ones that have a CLI right now: a turn that
        // is queued, or still starting its CLI, belongs to one of the others.
        let mut sessions = self.sessions.get_session_ids();
        for queued in self.tasks.limiter().cancel_all_sessions() {
            if !sessions.contains(&queued) {
                sessions.push(queued);
            }
        }
        let mut closing = Vec::new();
        let mut streams_ended = 0_usize;
        for id in &sessions {
            let streaming = self.sessions.get_session(id).is_some_and(|s| s.streaming);
            self.tasks.limiter().cancel_session(id);
            // The process is looked up first: ending it empties the slot it is found in.
            closing.push(self.chat.session_process(id));
            self.chat.kill_session_process(id);
            if streaming {
                streams_ended += 1;
                self.sessions.set_streaming(id, false);
                self.sessions
                    .broadcast_to_session(id, MessageType::STREAM_END, Map::new(), None);
            }
        }
        // The next message resumes the session: two CLIs on one transcript would branch it, so
        // the old ones are gone before this returns. One that ignores the polite kill is ended
        // for good after the grace period.
        let mut pids = Vec::new();
        for process in closing.into_iter().flatten() {
            pids.push(process.child_pid());
            if !self.chat.wait_for_ended(&process).await {
                tracing::error!(
                    session_id = process.session_id(),
                    "a CLI did not stop for the restart"
                );
            }
        }
        // One line for a support log, which otherwise shows nothing of a restart: what it ended.
        tracing::info!(
            sessions = sessions.len(),
            cli_pids = ?pids,
            streams_ended,
            "restart: ended the CLI processes and the running turns of the open sessions"
        );
        // Their close handlers have run: what the turns they ended left behind goes too. A
        // session keeps its record over a restart, so nothing else would clear a workflow that
        // would stay "running" in the window or a message held for a turn that will not end.
        for id in &sessions {
            self.chat.forget_turn_state(id);
        }
        // Built-in chats run again once the turns this ended are over, and a goal that was working
        // goes on as after a start of the app. Not while an update installs: the app is about to go,
        // and the next start goes on with them.
        self.native.finish_restart().await;
        if !self.install_gate.is_up() {
            self.resume_goals().await;
        }
    }

    /// [`Services::shutdown`], and then wait for the session registry to end every session's CLI
    /// (their kills issued and their processes gone). The exit path of the app runs this; the
    /// synchronous half alone cannot await the registry.
    pub async fn shutdown_all(&self) {
        self.shutdown();
        self.chat.shutdown().await;
        // A container reclaim that the CLIs' exit just started finishes before the app does.
        self.mcp.drain().await;
    }
}
