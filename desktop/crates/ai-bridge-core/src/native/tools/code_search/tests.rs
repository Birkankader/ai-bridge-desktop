//! `search_code` against a loopback embeddings endpoint whose vectors are a bag of the text's words:
//! enough likeness to tell a tile cache from an upload, and every request is on record.
use super::*;
use crate::native::tools::{PreparedTool, ToolExecutor};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const DIMS: usize = 96;

#[derive(Default)]
struct Seen {
    /// Every text sent, in order.
    inputs: Vec<String>,
    models: Vec<String>,
    authorizations: Vec<String>,
    requests: usize,
    /// The next requests answered 503.
    fail_next: usize,
    /// Every request answered with this status and body.
    refuse: Option<(u16, &'static str)>,
    /// How long a request that holds pieces of files waits before its answer.
    slow_documents: Option<Duration>,
    /// The requests holding pieces of files that are still answered; the ones after are refused.
    document_requests_left: Option<usize>,
}

impl Seen {
    fn documents(&self) -> Vec<&String> {
        self.inputs
            .iter()
            .filter(|input| input.starts_with("File: "))
            .collect()
    }
}

struct Server {
    url: String,
    seen: Arc<Mutex<Seen>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn bag(text: &str) -> Vec<f32> {
    let mut vector = vec![0f32; DIMS];
    for word in project_symbols::words(text) {
        let digest = Sha256::digest(word.as_bytes());
        vector[usize::from(u16::from_le_bytes([digest[0], digest[1]])) % DIMS] += 1.0;
    }
    vector
}

async fn request(socket: &mut TcpStream) -> Option<(String, Value)> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 16384];
    let end = loop {
        let read = socket.read(&mut buffer).await.ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&buffer[..read]);
        if let Some(at) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let headers = String::from_utf8_lossy(&bytes[..end]).into_owned();
    let length = headers.lines().find_map(|line| {
        line.split_once(':')
            .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
    })?;
    while bytes.len() < end + length {
        let read = socket.read(&mut buffer).await.ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
    Some((
        headers,
        serde_json::from_slice(&bytes[end..end + length]).ok()?,
    ))
}

async fn server() -> Server {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let url = format!("http://{}/v1/embeddings", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Seen::default()));
    let shared = seen.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let seen = shared.clone();
            tokio::spawn(async move {
                let Some((headers, body)) = request(&mut socket).await else {
                    return;
                };
                let inputs = body["input"]
                    .as_array()
                    .map(|inputs| {
                        inputs
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let (status, answer, wait) = {
                    let mut seen = lock(&seen);
                    seen.requests += 1;
                    seen.models
                        .push(body["model"].as_str().unwrap_or("").to_owned());
                    seen.authorizations.push(
                        headers
                            .lines()
                            .find_map(|line| {
                                line.split_once(':')
                                    .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
                                    .map(|(_, value)| value.trim().to_owned())
                            })
                            .unwrap_or_default(),
                    );
                    let documents = inputs.iter().any(|input| input.starts_with("File: "));
                    let spent = documents && seen.document_requests_left == Some(0);
                    if documents {
                        if let Some(left) = seen.document_requests_left.as_mut() {
                            *left = left.saturating_sub(1);
                        }
                    }
                    if let Some((status, words)) = seen.refuse {
                        (status, words.to_owned(), None)
                    } else if spent {
                        (400, r#"{"error":"quota used up"}"#.to_owned(), None)
                    } else if seen.fail_next > 0 {
                        seen.fail_next -= 1;
                        (503, "busy".to_owned(), None)
                    } else {
                        seen.inputs.extend(inputs.iter().cloned());
                        // In another order than asked: the `index` of an entry is what counts.
                        let data = inputs
                            .iter()
                            .enumerate()
                            .rev()
                            .map(|(index, input)| json!({"index": index, "embedding": bag(input)}))
                            .collect::<Vec<_>>();
                        let wait = seen
                            .slow_documents
                            .filter(|_| inputs.iter().any(|input| input.starts_with("File: ")));
                        (200, json!({"data": data}).to_string(), wait)
                    }
                };
                if let Some(wait) = wait {
                    tokio::time::sleep(wait).await;
                }
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                            answer.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    Server { url, seen, task }
}

const TILE_CACHE: &str = "package map;

/** Keeps decoded map tiles in memory. */
class TileCache {
    private final java.util.LinkedHashMap<String, byte[]> tiles = new java.util.LinkedHashMap<>();

    /** Drops the tiles used longest ago until the cache fits its budget. */
    void evictOldest(int budget) {
        while (tiles.size() > budget) {
            String first = tiles.keySet().iterator().next();
            tiles.remove(first); // marker-of-the-evict-body
        }
    }
}
";

const UPLOAD: &str = "package net;

class Upload {
    /** Sends the file again after a failure, waiting longer each time. */
    boolean sendWithRetry(byte[] file, int attempts) {
        for (int attempt = 0; attempt < attempts; attempt++) {
            if (send(file)) {
                return true;
            }
            backoff(attempt);
        }
        return false;
    }
}
";

const MODELS: &str = "# User defined 3D models

A model the user adds is loaded from the models folder of the workspace when the scene opens.
";

fn project(root: &Path) {
    std::fs::create_dir_all(root.join("src/map")).unwrap();
    std::fs::create_dir_all(root.join("src/net")).unwrap();
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("src/map/TileCache.java"), TILE_CACHE).unwrap();
    std::fs::write(root.join("src/net/Upload.java"), UPLOAD).unwrap();
    std::fs::write(root.join("docs/models.md"), MODELS).unwrap();
}

fn context(root: &Path, output: &Path, search: Option<Search>) -> ToolContext {
    ToolContext {
        roots: vec![root.to_path_buf()],
        isolated_worktree: false,
        session_id: "session".into(),
        run_id: "run".into(),
        tool_call_id: "call".into(),
        plan_mode: false,
        cancelled: Arc::new(AtomicBool::new(false)),
        output_dir: output.to_path_buf(),
        credential_env: None,
        command_env: Vec::new(),
        toolchain_home: None,
        skills_dir: output.join("skills"),
        data_dir: None,
        touched_dirs: Default::default(),
        read_files: None,
        checkpoint: None,
        processes: None,
        journal_emitter: None,
        on_process_change: None,
        web_search: None,
        code_search: search,
        force_card: false,
        formatter: None,
        command_sandbox: true,
    }
}

/// A project, the app's data folder, and a search bound to a model of `server`.
struct Rig {
    root: tempfile::TempDir,
    data: tempfile::TempDir,
    index: Arc<CodeIndex>,
}

impl Rig {
    fn new() -> Self {
        let (root, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        project(root.path());
        let index = Arc::new(CodeIndex::new(data.path()));
        Self { root, data, index }
    }

    fn search(&self, server: &Server, model: &str) -> Search {
        Search {
            index: self.index.clone(),
            embedder: Arc::new(Embedder::for_test(&server.url, model)),
            source: None,
        }
    }

    fn context(&self, search: &Search) -> ToolContext {
        context(
            self.root.path(),
            &self.data.path().join("output"),
            Some(search.clone()),
        )
    }

    /// The one index folder under the data folder.
    fn index_dir(&self) -> PathBuf {
        let mut folders = std::fs::read_dir(self.data.path().join(store::FOLDER))
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .collect::<Vec<_>>();
        assert_eq!(folders.len(), 1, "{folders:?}");
        folders.remove(0)
    }
}

async fn ask(context: &ToolContext, args: Value) -> Result<Value, String> {
    match ToolExecutor::new()
        .prepare(context, "search_code", &args)
        .await?
    {
        PreparedTool::ReadOnly(value) => Ok(value),
        PreparedTool::Action(_) => panic!("search_code asked for approval"),
    }
}

fn text(result: &Value) -> &str {
    result["content"].as_str().unwrap()
}

/// The file the first result names.
fn first(result: &Value) -> &str {
    text(result).lines().next().unwrap_or("")
}

#[tokio::test]
async fn a_search_finds_the_piece_that_says_what_was_asked_and_shows_its_source() {
    let (rig, server) = (Rig::new(), server().await);
    let search = rig.search(&server, "test-embed");
    let context = rig.context(&search);
    let tiles = ask(
        &context,
        json!({"query":"drop the oldest tiles when the cache is over its budget"}),
    )
    .await
    .unwrap();
    assert!(first(&tiles).starts_with("1. "), "{}", text(&tiles));
    assert!(
        first(&tiles).contains("TileCache.java lines 1-14"),
        "{}",
        text(&tiles)
    );
    assert!(
        first(&tiles).contains("defines TileCache, evictOldest"),
        "{}",
        text(&tiles)
    );
    // The source comes with it, numbered as read_file numbers lines.
    assert!(
        text(&tiles).contains("\n8:     void evictOldest(int budget) {\n"),
        "{}",
        text(&tiles)
    );
    assert!(text(&tiles).contains("not proof"), "{}", text(&tiles));
    assert_eq!(tiles["resultCount"], 3);
    assert_eq!(tiles["sourceFiles"], 3);
    assert_eq!(tiles["indexing"], false);
    let upload = ask(
        &context,
        json!({"query":"send a file again after a failure"}),
    )
    .await
    .unwrap();
    assert!(first(&upload).contains("Upload.java"), "{}", text(&upload));
    let models = ask(
        &context,
        json!({"query":"which folder are the models a user adds loaded from","limit":1}),
    )
    .await
    .unwrap();
    assert!(first(&models).contains("models.md"), "{}", text(&models));
    assert_eq!(models["resultCount"], 1);
    {
        let seen = lock(&server.seen);
        assert!(seen
            .authorizations
            .iter()
            .all(|value| value == "Bearer test-key"));
        assert!(seen.models.iter().all(|model| model == "test-embed"));
        // Each piece was sent once, under its path, and each question once.
        assert_eq!(seen.documents().len(), 3);
        assert!(seen.documents()[0].starts_with("File: docs/models.md\n"));
        assert_eq!(seen.inputs.len(), 6);
    }
    // What is kept holds no source text: a method's body is nowhere in it.
    let dir = rig.index_dir();
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        names.push(entry.file_name().to_string_lossy().into_owned());
        let bytes = std::fs::read(entry.path()).unwrap();
        let kept = String::from_utf8_lossy(&bytes);
        assert!(!kept.contains("marker-of-the-evict-body"), "{names:?}");
        assert!(!kept.contains("keySet"), "{names:?}");
    }
    names.sort();
    assert_eq!(names.len(), 5, "{names:?}");
    assert_eq!(names[1], "index.json");
    assert_eq!(names[2], "terms.bin");
    assert_eq!(names[3], "vectors.bin");
    assert_eq!(names[4], "write.lock");
    assert!(names[0].starts_with("files-"), "{names:?}");
    // The model reads the text, not the counts beside it.
    let read = crate::native::tools::tool_text(&tiles);
    assert!(read.starts_with("1. "), "{read}");
    assert!(
        !read.contains("resultCount") && !read.contains("indexedFiles"),
        "{read}"
    );
}

#[tokio::test]
async fn a_later_search_embeds_only_what_changed_also_in_another_process() {
    let (rig, server) = (Rig::new(), server().await);
    let search = rig.search(&server, "test-embed");
    let context = rig.context(&search);
    let documents = || lock(&server.seen).documents().len();
    ask(&context, json!({"query":"tile cache"})).await.unwrap();
    assert_eq!(documents(), 3);
    ask(&context, json!({"query":"tile cache"})).await.unwrap();
    assert_eq!(documents(), 3);
    // One file changes: its piece is the only text sent again.
    let upload = rig.root.path().join("src/net/Upload.java");
    std::fs::write(
        &upload,
        format!("{UPLOAD}\n// The queue of uploads that wait is in UploadQueue.\n"),
    )
    .unwrap();
    // A file that is gone leaves the results.
    std::fs::remove_file(rig.root.path().join("docs/models.md")).unwrap();
    let after = ask(&context, json!({"query":"the queue of uploads that wait"}))
        .await
        .unwrap();
    assert_eq!(documents(), 4);
    assert!(first(&after).contains("Upload.java"), "{}", text(&after));
    assert!(!text(&after).contains("models.md"), "{}", text(&after));
    assert_eq!(after["sourceFiles"], 2);
    // A process that starts later reads what the first one wrote.
    let later = Search {
        index: Arc::new(CodeIndex::new(rig.data.path())),
        ..search.clone()
    };
    let again = ask(
        &rig.context(&later),
        json!({"query":"the queue of uploads that wait"}),
    )
    .await
    .unwrap();
    assert_eq!(documents(), 4);
    assert_eq!(first(&again), first(&after));
    assert!(!text(&again).contains("models.md"), "{}", text(&again));
}

#[tokio::test]
async fn path_and_glob_narrow_a_search_and_a_name_in_the_question_counts() {
    let (rig, server) = (Rig::new(), server().await);
    let search = rig.search(&server, "test-embed");
    let context = rig.context(&search);
    let narrowed = ask(
        &context,
        json!({"query":"drop the oldest tiles when the cache is over its budget","path":"src/net"}),
    )
    .await
    .unwrap();
    assert_eq!(narrowed["resultCount"], 1);
    assert!(
        first(&narrowed).contains("Upload.java"),
        "{}",
        text(&narrowed)
    );
    let globbed = ask(
        &context,
        json!({"query":"drop the oldest tiles when the cache is over its budget","glob":"*.md"}),
    )
    .await
    .unwrap();
    assert_eq!(globbed["resultCount"], 1);
    assert!(first(&globbed).contains("models.md"), "{}", text(&globbed));
    let one_file = ask(
        &context,
        json!({"query":"anything at all","path":"src/map/TileCache.java"}),
    )
    .await
    .unwrap();
    assert_eq!(one_file["resultCount"], 1);
    let nowhere = ask(&context, json!({"query":"tiles","glob":"*.rs"}))
        .await
        .unwrap();
    assert_eq!(nowhere["resultCount"], 0);
    assert!(
        text(&nowhere).contains("No source file under this path and glob"),
        "{}",
        text(&nowhere)
    );
    // The ranking by names alone: a question that is only a definition's words finds it.
    let manifest = store::load_manifest(
        &rig.index_dir(),
        &paths::canonical_roots(&context.roots).unwrap()[0],
    );
    let scope = Scope {
        below: "",
        whole_file: false,
        glob: None,
    };
    let named = rank(
        &manifest,
        &Vectors::default(),
        &Terms::default(),
        &scope,
        &[0.0; DIMS],
        &question_words("where is send with retry"),
        8,
    )
    .unwrap();
    assert_eq!(named.hits.len(), 1);
    assert_eq!(named.hits[0].file, "src/net/Upload.java");
    assert_eq!((named.pieces, named.unembedded), (3, 3));
    // The ranking by words alone: words only a piece's body holds find it, and words no piece
    // holds find nothing.
    let terms = Terms::load(&rig.index_dir());
    assert_eq!(terms.len(), 3);
    let worded = rank(
        &manifest,
        &Vectors::default(),
        &terms,
        &scope,
        &[0.0; DIMS],
        &question_words("attempts backoff"),
        8,
    )
    .unwrap();
    assert_eq!(worded.hits.len(), 1);
    assert_eq!(worded.hits[0].file, "src/net/Upload.java");
    let unknown = rank(
        &manifest,
        &Vectors::default(),
        &terms,
        &scope,
        &[0.0; DIMS],
        &question_words("zebra"),
        8,
    )
    .unwrap();
    assert!(unknown.hits.is_empty());
    for (args, problem) in [
        (json!({}), "query must say"),
        (json!({"query":"  "}), "query must say"),
        (
            json!({"query":"x","limit":0}),
            "limit must be between 1 and 30",
        ),
        (
            json!({"query":"x","limit":31}),
            "limit must be between 1 and 30",
        ),
        (json!({"query":"x","path":"../outside"}), ""),
        (
            json!({"query":"x","name":"y"}),
            "Unknown tool argument `name`",
        ),
    ] {
        let error = ask(&context, args.clone()).await.unwrap_err();
        assert!(error.contains(problem), "{args}: {error}");
    }
}

/// An index made before the words of pieces were kept gets them at its next pass, from the files
/// read again, and nothing is embedded again.
#[tokio::test]
async fn an_index_without_words_gets_them_without_embedding_again() {
    let (rig, server) = (Rig::new(), server().await);
    let search = rig.search(&server, "test-embed");
    let documents = || lock(&server.seen).documents().len();
    ask(&rig.context(&search), json!({"query":"tile cache"}))
        .await
        .unwrap();
    assert_eq!(documents(), 3);
    let terms = rig.index_dir().join("terms.bin");
    assert!(terms.is_file());
    std::fs::remove_file(&terms).unwrap();
    // A process that starts later, as the app does after an update.
    let later = Search {
        index: Arc::new(CodeIndex::new(rig.data.path())),
        ..search.clone()
    };
    let found = ask(&rig.context(&later), json!({"query":"attempts backoff"}))
        .await
        .unwrap();
    assert_eq!(documents(), 3);
    assert_eq!(Terms::load(&rig.index_dir()).len(), 3);
    assert!(first(&found).contains("Upload.java"), "{}", text(&found));
}

#[tokio::test]
async fn another_model_starts_the_index_again_and_no_model_means_no_tool() {
    let (rig, server) = (Rig::new(), server().await);
    let first_model = rig.search(&server, "test-embed");
    ask(&rig.context(&first_model), json!({"query":"tile cache"}))
        .await
        .unwrap();
    assert_eq!(lock(&server.seen).documents().len(), 3);
    let second_model = rig.search(&server, "Qwen3-Embedding-8B");
    let result = ask(&rig.context(&second_model), json!({"query":"tile cache"}))
        .await
        .unwrap();
    assert!(
        first(&result).contains("TileCache.java"),
        "{}",
        text(&result)
    );
    {
        let seen = lock(&server.seen);
        // Every piece again, for the new model, and its question with what that model wants before it.
        assert_eq!(seen.documents().len(), 6);
        assert_eq!(
            seen.models.last().map(String::as_str),
            Some("Qwen3-Embedding-8B")
        );
        assert!(seen
            .inputs
            .iter()
            .any(|input| input.starts_with("Instruct: ") && input.ends_with("Query: tile cache")));
    }
    let listed = rig.index.list();
    assert_eq!(listed["indexes"].as_array().unwrap().len(), 1);
    assert_eq!(listed["indexes"][0]["model"], "Qwen3-Embedding-8B");
    assert_eq!(listed["indexes"][0]["pieces"], 3);
    assert!(listed["bytes"].as_u64().unwrap() > 0);
    let off = context(rig.root.path(), &rig.data.path().join("output"), None);
    let error = ask(&off, json!({"query":"tile cache"})).await.unwrap_err();
    assert!(error.contains("names no embedding model"), "{error}");
}

#[tokio::test]
async fn a_refused_request_is_said_and_a_busy_server_is_asked_again() {
    let (rig, server) = (Rig::new(), server().await);
    let search = rig.search(&server, "missing-model");
    let context = rig.context(&search);
    lock(&server.seen).refuse = Some((
        404,
        r#"{"error":{"message":"model missing-model not found"}}"#,
    ));
    let error = ask(&context, json!({"query":"tile cache"}))
        .await
        .unwrap_err();
    assert!(error.contains("HTTP 404"), "{error}");
    assert!(error.contains("model missing-model not found"), "{error}");
    assert!(!error.contains("test-key"), "{error}");
    // The refused question was the answer at once; the pass beside it ends on the same refusal.
    rig.index.settled().await;
    // Nothing is tried again for a refusal that another try cannot change.
    let refused = lock(&server.seen).requests;
    assert!(refused <= 2, "{refused}");
    {
        let mut seen = lock(&server.seen);
        seen.refuse = None;
        seen.fail_next = 2;
    }
    // The failed pass is not started again at once, so the answer comes from an empty index and
    // says why; the question itself went through after the server was busy twice.
    let partial = ask(&context, json!({"query":"tile cache"})).await.unwrap();
    assert!(
        text(&partial).contains("could not be brought up to date"),
        "{}",
        text(&partial)
    );
    assert!(text(&partial).contains("HTTP 404"), "{}", text(&partial));
    assert_eq!(lock(&server.seen).fail_next, 0);
}

#[tokio::test]
async fn a_pass_that_a_refusal_ends_keeps_the_files_it_had_finished() {
    let server = server().await;
    let (root, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // Forty files of one piece each: a batch of 32 in two requests, then a batch of 8.
    for file in 0..40 {
        std::fs::write(
            root.path().join(format!("Part{file:02}.java")),
            format!("class Part{file:02} {{ int value{file}; }}\n"),
        )
        .unwrap();
    }
    lock(&server.seen).document_requests_left = Some(2);
    let search = |index: Arc<CodeIndex>| Search {
        index,
        embedder: Arc::new(Embedder::for_test(&server.url, "test-embed")),
        source: None,
    };
    let output = data.path().join("output");
    let first = search(Arc::new(CodeIndex::new(data.path())));
    let partial = ask(
        &context(root.path(), &output, Some(first)),
        json!({"query":"part value","limit":30}),
    )
    .await
    .unwrap();
    assert!(
        text(&partial).contains("could not be brought up to date"),
        "{}",
        text(&partial)
    );
    assert!(
        text(&partial).contains("quota used up"),
        "{}",
        text(&partial)
    );
    assert_eq!(partial["indexedFiles"], 32);
    assert_eq!(partial["sourceFiles"], 40);
    assert_eq!(lock(&server.seen).documents().len(), 32);
    // The app starts again and the server answers again: only the eight files left are sent.
    lock(&server.seen).document_requests_left = None;
    let second = search(Arc::new(CodeIndex::new(data.path())));
    let whole = ask(
        &context(root.path(), &output, Some(second)),
        json!({"query":"part value","limit":30}),
    )
    .await
    .unwrap();
    assert_eq!(whole["indexedFiles"], 40);
    assert!(
        !text(&whole).contains("could not be brought up to date"),
        "{}",
        text(&whole)
    );
    assert_eq!(lock(&server.seen).documents().len(), 40);
}

#[tokio::test]
async fn a_search_that_cannot_wait_answers_from_what_there_is_and_says_so() {
    let server = server().await;
    let (root, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    project(root.path());
    lock(&server.seen).slow_documents = Some(Duration::from_millis(700));
    let search = Search {
        index: Arc::new(CodeIndex::with_wait(data.path(), Duration::from_millis(50))),
        embedder: Arc::new(Embedder::for_test(&server.url, "test-embed")),
        source: None,
    };
    let context = context(
        root.path(),
        &data.path().join("output"),
        Some(search.clone()),
    );
    let early = ask(&context, json!({"query":"tile cache"})).await.unwrap();
    assert_eq!(early["indexing"], true);
    assert!(
        text(&early).contains("still being built: 0 of "),
        "{}",
        text(&early)
    );
    // Another process meanwhile reads only: the first one holds the index.
    let other = Search {
        index: Arc::new(CodeIndex::with_wait(data.path(), Duration::from_millis(50))),
        ..search.clone()
    };
    let beside = ask(
        &self::context(root.path(), &data.path().join("output"), Some(other)),
        json!({"query":"tile cache"}),
    )
    .await
    .unwrap();
    assert!(
        text(&beside).contains("AI Bridge process is adding to this project"),
        "{}",
        text(&beside)
    );
    // The pass goes on beside the turn; a later search finds it done.
    let mut found = None;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let result = ask(&context, json!({"query":"tile cache"})).await.unwrap();
        if result["indexing"] == false && result["resultCount"] == 3 {
            found = Some(result);
            break;
        }
    }
    let found = found.expect("the index was never finished");
    assert!(first(&found).contains("TileCache.java"), "{}", text(&found));
    assert_eq!(lock(&server.seen).documents().len(), 3);
}

#[tokio::test]
async fn ignored_and_secret_files_never_reach_the_embedding_model() {
    let (rig, server) = (Rig::new(), server().await);
    let root = rig.root.path();
    std::fs::write(root.join(".gitignore"), "build/\n").unwrap();
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::write(
        root.join("build/Generated.java"),
        "class Generated { int ignoredmarker; }\n",
    )
    .unwrap();
    std::fs::write(root.join(".env"), "TOKEN=secretmarker\n").unwrap();
    std::fs::write(root.join("data.json"), "{\"jsonmarker\": 1}\n").unwrap();
    std::fs::write(
        root.join("big.js"),
        format!("var minifiedmarker={};\n", "1,".repeat(300_000)),
    )
    .unwrap();
    std::fs::write(
        root.join("bundle.js"),
        format!("var widemarker=[{}];\n", "0,".repeat(20_000)),
    )
    .unwrap();
    let search = rig.search(&server, "test-embed");
    let result = ask(
        &rig.context(&search),
        json!({"query":"generated secret token"}),
    )
    .await
    .unwrap();
    let seen = lock(&server.seen);
    for marker in [
        "ignoredmarker",
        "secretmarker",
        "jsonmarker",
        "minifiedmarker",
        "widemarker",
    ] {
        assert!(
            seen.inputs.iter().all(|input| !input.contains(marker)),
            "{marker}"
        );
    }
    assert_eq!(seen.documents().len(), 3);
    // The two scripts count as source files that hold nothing to search.
    assert_eq!(result["sourceFiles"], 5);
    assert_eq!(result["indexedFiles"], 5);
}

#[tokio::test]
async fn a_childs_work_tree_reads_the_vectors_of_the_folder_it_was_copied_from() {
    let (rig, server) = (Rig::new(), server().await);
    let search = rig.search(&server, "test-embed");
    ask(&rig.context(&search), json!({"query":"tile cache"}))
        .await
        .unwrap();
    assert_eq!(lock(&server.seen).documents().len(), 3);
    let tree = tempfile::tempdir().unwrap();
    project(tree.path());
    std::fs::write(
        tree.path().join("src/net/Upload.java"),
        format!("{UPLOAD}\n// The child added a resumable upload.\n"),
    )
    .unwrap();
    let child = Search {
        source: Some(
            paths::canonical_roots(&[rig.root.path().to_path_buf()])
                .unwrap()
                .remove(0),
        ),
        ..search.clone()
    };
    let result = ask(
        &context(tree.path(), &rig.data.path().join("output"), Some(child)),
        json!({"query":"a resumable upload the child added"}),
    )
    .await
    .unwrap();
    assert!(first(&result).contains("Upload.java"), "{}", text(&result));
    // The result names the child's own file, and only its changed piece was new.
    let own = paths::canonical_roots(&[tree.path().to_path_buf()])
        .unwrap()
        .remove(0);
    assert!(
        first(&result).contains(&own.join("src").display().to_string()),
        "{}",
        text(&result)
    );
    assert_eq!(lock(&server.seen).documents().len(), 4);
    // One index, and no manifest of the work tree in it.
    let manifests = std::fs::read_dir(rig.index_dir())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("files-"))
        .count();
    assert_eq!(manifests, 1);
}

#[tokio::test]
async fn deleting_the_indexes_removes_them_and_the_next_search_makes_one_again() {
    let (rig, server) = (Rig::new(), server().await);
    let search = rig.search(&server, "test-embed");
    let context = rig.context(&search);
    ask(&context, json!({"query":"tile cache"})).await.unwrap();
    let listed = rig.index.list();
    assert_eq!(listed["indexes"].as_array().unwrap().len(), 1);
    assert_eq!(
        listed["indexes"][0]["name"],
        rig.root
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .as_ref()
    );
    let index = rig.index.clone();
    tokio::task::spawn_blocking(move || index.delete_all())
        .await
        .unwrap()
        .unwrap();
    assert!(!rig.data.path().join(store::FOLDER).exists());
    assert_eq!(rig.index.list()["indexes"], json!([]));
    assert_eq!(rig.index.list()["bytes"], 0);
    let again = ask(&context, json!({"query":"tile cache"})).await.unwrap();
    assert!(first(&again).contains("TileCache.java"), "{}", text(&again));
    assert_eq!(lock(&server.seen).documents().len(), 6);
}

#[tokio::test]
async fn a_turns_start_brings_the_index_up_to_date_without_a_search() {
    let (rig, server) = (Rig::new(), server().await);
    let search = rig.search(&server, "test-embed");
    rig.index.warm(&search, &[rig.root.path().to_path_buf()]);
    for _ in 0..200 {
        if lock(&server.seen).documents().len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(lock(&server.seen).documents().len(), 3);
    // No question was asked: only pieces of files were sent.
    assert_eq!(lock(&server.seen).inputs.len(), 3);
    // A second start soon after does not walk the folder again.
    std::fs::write(rig.root.path().join("src/New.java"), "class New {}\n").unwrap();
    rig.index.warm(&search, &[rig.root.path().to_path_buf()]);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(lock(&server.seen).documents().len(), 3);
    // A search does, and finds the new file.
    let result = ask(&rig.context(&search), json!({"query":"class New"}))
        .await
        .unwrap();
    assert_eq!(result["sourceFiles"], 4);
    assert_eq!(lock(&server.seen).documents().len(), 4);
}

#[test]
fn a_profile_with_an_embedding_model_and_a_known_endpoint_has_an_embedder() {
    let profile = |public: Value| crate::native::config::Profile {
        id: "p".into(),
        public,
        api_key: "key".into(),
        simulation: None,
        oauth: None,
    };
    let endpoint = "https://gateway.example/v1/chat/completions";
    assert!(Embedder::for_profile(&profile(json!({"endpoint":endpoint,"model":"m"}))).is_none());
    assert!(Embedder::for_profile(&profile(
        json!({"endpoint":endpoint,"model":"m","embeddingModel":"  "})
    ))
    .is_none());
    assert!(Embedder::for_profile(&profile(
        json!({"endpoint":"https://gateway.example/custom","embeddingModel":"e"})
    ))
    .is_none());
    let embedder = Embedder::for_profile(&profile(
        json!({"endpoint":endpoint,"model":"m","embeddingModel":" Qwen3-Embedding-8B "}),
    ))
    .unwrap();
    assert_eq!(embedder.model(), "Qwen3-Embedding-8B");
    assert_eq!(
        embedder.source(),
        "https://gateway.example/v1/embeddings|Qwen3-Embedding-8B|1"
    );
}
