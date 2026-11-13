//! What a project's index keeps on disk, under `<data dir>/code-index/<folder id>/`.
//!
//! - `vectors.bin`: one record a piece, added at the end as pieces are embedded. A piece is known by
//!   the hash of its text, so the same text in another clone or work tree of the project needs no
//!   new vector, and a changed file costs only its changed pieces.
//! - `files-<digest of the folder's path>.json`: which pieces each file of one folder has, with the
//!   file's length and modification time, so a later pass reads only the files that changed.
//! - `index.json`: the embedding source the vectors were made with, and the folder's name for the
//!   list in Settings.
//! - `write.lock`: held by the one process that adds to the index.
//!
//! None of these holds source text: a vector, a hash, a path, line numbers and the names of
//! definitions. Everything here can be made again from the project, so a file that cannot be read
//! is the same as a file that is not there.
use super::embed::Packed;
use crate::settings::atomic_json::atomic_write_bytes;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) const FOLDER: &str = "code-index";
const VECTORS: &str = "vectors.bin";
const META: &str = "index.json";
pub(super) const LOCK: &str = "write.lock";
const MAGIC: &[u8; 8] = b"AIBCIDX1";
const HEADER: usize = 16;
pub(super) type Hash = [u8; 16];

/// The vectors of a project, in memory.
#[derive(Default)]
pub(super) struct Vectors {
    /// The numbers of each vector; zero until the first one arrives.
    dims: usize,
    rows: HashMap<Hash, u32>,
    scales: Vec<f32>,
    values: Vec<i8>,
    /// The bytes of `vectors.bin` these were read from or have written.
    pub(super) file_len: u64,
}

impl Vectors {
    pub(super) fn len(&self) -> usize {
        self.scales.len()
    }

    pub(super) fn dims(&self) -> usize {
        self.dims
    }

    pub(super) fn has(&self, hash: &Hash) -> bool {
        self.rows.contains_key(hash)
    }

    pub(super) fn get(&self, hash: &Hash) -> Option<(f32, &[i8])> {
        let row = *self.rows.get(hash)? as usize;
        Some((
            self.scales[row],
            &self.values[row * self.dims..(row + 1) * self.dims],
        ))
    }

    fn record_len(&self) -> usize {
        16 + 4 + self.dims
    }

    /// Takes one vector in. `false` when it has another size than the ones already here.
    fn insert(&mut self, hash: Hash, packed: &Packed) -> bool {
        if self.dims == 0 {
            self.dims = packed.values.len();
        }
        if packed.values.len() != self.dims || self.dims == 0 {
            return false;
        }
        if self.rows.contains_key(&hash) {
            return true;
        }
        self.rows.insert(hash, self.scales.len() as u32);
        self.scales.push(packed.scale);
        self.values.extend_from_slice(&packed.values);
        true
    }

    /// The vectors a file holds. A file that is missing, is not one of ours or ends in half a
    /// record gives what could be read; `file_len` is the length of the part that was whole.
    pub(super) fn load(dir: &Path) -> Vectors {
        let mut vectors = Vectors::default();
        let Ok(mut file) = std::fs::File::open(dir.join(VECTORS)) else {
            return vectors;
        };
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() || bytes.len() < HEADER || &bytes[..8] != MAGIC {
            return vectors;
        }
        let dims = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if dims == 0 || dims > super::embed::MAX_DIMS {
            return vectors;
        }
        vectors.dims = dims;
        let record = vectors.record_len();
        let records = (bytes.len() - HEADER) / record;
        vectors.scales.reserve(records);
        vectors.values.reserve(records * dims);
        for index in 0..records {
            let at = HEADER + index * record;
            let mut hash = [0u8; 16];
            hash.copy_from_slice(&bytes[at..at + 16]);
            let scale = f32::from_le_bytes([
                bytes[at + 16],
                bytes[at + 17],
                bytes[at + 18],
                bytes[at + 19],
            ]);
            if vectors.rows.contains_key(&hash) {
                continue;
            }
            vectors.rows.insert(hash, vectors.scales.len() as u32);
            vectors.scales.push(scale);
            vectors.values.extend(
                bytes[at + 20..at + record]
                    .iter()
                    .map(|byte| i8::from_le_bytes([*byte])),
            );
        }
        vectors.file_len = (HEADER + records * record) as u64;
        vectors
    }

    fn bytes_of(&self, hash: &Hash, packed: &Packed) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.record_len());
        bytes.extend_from_slice(hash);
        bytes.extend_from_slice(&packed.scale.to_le_bytes());
        bytes.extend(packed.values.iter().map(|value| value.to_le_bytes()[0]));
        bytes
    }

    /// Adds vectors to memory and to the end of the file. Only the holder of the write lock calls
    /// this. The file is cut back to its last whole record first, so half a record a crash left is
    /// written over, not kept in the middle.
    pub(super) fn append(&mut self, dir: &Path, added: &[(Hash, Packed)]) -> Result<(), String> {
        let mut out = Vec::new();
        for (hash, packed) in added {
            if self.has(hash) {
                continue;
            }
            if !self.insert(*hash, packed) {
                return Err(format!(
                    "The embedding model answered a vector of {} numbers where the index holds {}; the index was made with another model.",
                    packed.values.len(),
                    self.dims
                ));
            }
            out.extend(self.bytes_of(hash, packed));
        }
        if out.is_empty() {
            return Ok(());
        }
        let path = dir.join(VECTORS);
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|error| format!("The code index could not be written ({error})."))?;
        let write = |file: &mut std::fs::File, at: u64, bytes: &[u8]| -> std::io::Result<()> {
            file.set_len(at)?;
            file.seek(SeekFrom::Start(at))?;
            file.write_all(bytes)
        };
        let result = if self.file_len < HEADER as u64 {
            let mut header = Vec::with_capacity(HEADER + out.len());
            header.extend_from_slice(MAGIC);
            header.extend_from_slice(&(self.dims as u32).to_le_bytes());
            header.extend_from_slice(&[0u8; 4]);
            header.extend_from_slice(&out);
            write(&mut file, 0, &header).map(|()| header.len() as u64)
        } else {
            write(&mut file, self.file_len, &out).map(|()| self.file_len + out.len() as u64)
        };
        match result {
            Ok(len) => {
                self.file_len = len;
                Ok(())
            }
            Err(error) => Err(format!("The code index could not be written ({error}).")),
        }
    }

    /// Writes the file again with only the vectors `live` names, and forgets the rest.
    pub(super) fn keep_only(&mut self, dir: &Path, live: &HashSet<Hash>) -> Result<(), String> {
        let mut kept = Vectors {
            dims: self.dims,
            ..Vectors::default()
        };
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&(self.dims as u32).to_le_bytes());
        bytes.extend_from_slice(&[0u8; 4]);
        for hash in live {
            let Some((scale, values)) = self.get(hash) else {
                continue;
            };
            let packed = Packed {
                scale,
                values: values.to_vec(),
            };
            bytes.extend(kept.bytes_of(hash, &packed));
            kept.insert(*hash, &packed);
        }
        atomic_write_bytes(&dir.join(VECTORS), &bytes, true)
            .map_err(|error| format!("The code index could not be written ({error})."))?;
        kept.file_len = bytes.len() as u64;
        *self = kept;
        Ok(())
    }
}

/// One piece of a file as the index remembers it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PieceRef {
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) hash: Hash,
    pub(super) inside: String,
    pub(super) names: Vec<String>,
}

/// A file as it was when its pieces were cut.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct FileEntry {
    pub(super) len: u64,
    /// Nanoseconds since 1970; zero when the file system gave none.
    pub(super) modified: u64,
    pub(super) pieces: Vec<PieceRef>,
}

/// The files of one folder, by their path below it with `/`.
pub(super) type Manifest = BTreeMap<String, Arc<FileEntry>>;

#[derive(Serialize, Deserialize)]
struct StoredFile {
    len: u64,
    modified: u64,
    pieces: Vec<(u32, u32, String, String, Vec<String>)>,
}

#[derive(Serialize, Deserialize)]
struct StoredManifest {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    root: String,
    files: BTreeMap<String, StoredFile>,
}

fn hex(hash: &Hash) -> String {
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Hash> {
    if text.len() != 32 || !text.is_ascii() {
        return None;
    }
    let mut hash = [0u8; 16];
    for (index, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(hash)
}

/// The manifest file of one folder: named by the folder's path, so two work trees of one project
/// keep theirs apart.
fn manifest_path(dir: &Path, root: &Path) -> PathBuf {
    let text = crate::native::memory::folder::normalized(root);
    let digest = <sha2::Sha256 as sha2::Digest>::digest(text.as_bytes());
    let name = digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    dir.join(format!("files-{name}.json"))
}

fn parse_manifest(bytes: &[u8]) -> Option<(String, Manifest)> {
    let stored: StoredManifest = serde_json::from_slice(bytes).ok()?;
    if stored.schema_version != 1 {
        return None;
    }
    let mut manifest = Manifest::new();
    for (path, file) in stored.files {
        let pieces = file
            .pieces
            .into_iter()
            .map(|(start, end, hash, inside, names)| {
                Some(PieceRef {
                    start,
                    end,
                    hash: unhex(&hash)?,
                    inside,
                    names,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        manifest.insert(
            path,
            Arc::new(FileEntry {
                len: file.len,
                modified: file.modified,
                pieces,
            }),
        );
    }
    Some((stored.root, manifest))
}

/// The manifest of `root`, or an empty one.
pub(super) fn load_manifest(dir: &Path, root: &Path) -> Manifest {
    std::fs::read(manifest_path(dir, root))
        .ok()
        .and_then(|bytes| parse_manifest(&bytes))
        .map(|(_, manifest)| manifest)
        .unwrap_or_default()
}

pub(super) fn save_manifest(dir: &Path, root: &Path, manifest: &Manifest) -> Result<(), String> {
    let stored = StoredManifest {
        schema_version: 1,
        root: root.to_string_lossy().into_owned(),
        files: manifest
            .iter()
            .map(|(path, file)| {
                (
                    path.clone(),
                    StoredFile {
                        len: file.len,
                        modified: file.modified,
                        pieces: file
                            .pieces
                            .iter()
                            .map(|piece| {
                                (
                                    piece.start,
                                    piece.end,
                                    hex(&piece.hash),
                                    piece.inside.clone(),
                                    piece.names.clone(),
                                )
                            })
                            .collect(),
                    },
                )
            })
            .collect(),
    };
    let bytes = serde_json::to_vec(&stored).map_err(|error| error.to_string())?;
    atomic_write_bytes(&manifest_path(dir, root), &bytes, true)
        .map_err(|error| format!("The code index could not be written ({error})."))
}

/// The hashes every manifest of a project names, the one of `current` taken from memory. A manifest
/// whose folder is gone is removed: nothing will read it again.
pub(super) fn live_hashes(dir: &Path, current: &Path, manifest: &Manifest) -> HashSet<Hash> {
    let mut live = manifest
        .values()
        .flat_map(|file| file.pieces.iter().map(|piece| piece.hash))
        .collect::<HashSet<_>>();
    let own = manifest_path(dir, current);
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("files-") || !name.ends_with(".json") || path == own {
            continue;
        }
        let parsed = std::fs::read(&path)
            .ok()
            .and_then(|bytes| parse_manifest(&bytes));
        match parsed {
            Some((root, other)) if Path::new(&root).is_dir() => {
                live.extend(
                    other
                        .values()
                        .flat_map(|file| file.pieces.iter().map(|piece| piece.hash)),
                );
            }
            _ => {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    live
}

/// What `index.json` says the vectors were made with.
pub(super) fn source(dir: &Path) -> Option<String> {
    let meta: Value = serde_json::from_slice(&std::fs::read(dir.join(META)).ok()?).ok()?;
    (meta["schemaVersion"] == 1)
        .then(|| meta["source"].as_str().map(str::to_owned))
        .flatten()
}

pub(super) fn save_meta(
    dir: &Path,
    source: &str,
    model: &str,
    name: &str,
    path: &Path,
) -> Result<(), String> {
    let mut paths = std::fs::read(dir.join(META))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(|meta| meta["source"] == source)
        .and_then(|meta| meta["paths"].as_array().cloned())
        .unwrap_or_default();
    let shown = json!(path.to_string_lossy());
    if !paths.contains(&shown) {
        paths.push(shown);
    }
    let meta = json!({
        "schemaVersion": 1,
        "source": source,
        "model": model,
        "name": name,
        "paths": paths,
        "updatedAt": crate::time::iso_now(),
    });
    atomic_write_bytes(&dir.join(META), meta.to_string().as_bytes(), true)
        .map_err(|error| format!("The code index could not be written ({error})."))
}

/// Removes what an index holds, the lock file aside: its holder still has it open.
pub(super) fn clear(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy() != LOCK {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// One project's index as Settings lists it.
pub(super) fn described(dir: &Path) -> Option<Value> {
    let id = dir.file_name()?.to_string_lossy().into_owned();
    let meta: Value = serde_json::from_slice(&std::fs::read(dir.join(META)).ok()?).ok()?;
    let mut bytes = 0;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        bytes += entry.metadata().map_or(0, |metadata| metadata.len());
    }
    let dims = std::fs::File::open(dir.join(VECTORS))
        .ok()
        .and_then(|mut file| {
            let mut header = [0u8; HEADER];
            file.read_exact(&mut header).ok()?;
            (&header[..8] == MAGIC)
                .then(|| u32::from_le_bytes([header[8], header[9], header[10], header[11]]))
        })
        .unwrap_or(0) as u64;
    let vectors_len = std::fs::metadata(dir.join(VECTORS)).map_or(0, |metadata| metadata.len());
    let pieces = if dims == 0 {
        0
    } else {
        vectors_len.saturating_sub(HEADER as u64) / (20 + dims)
    };
    Some(json!({
        "id": id,
        "name": meta["name"],
        "model": meta["model"],
        "paths": meta["paths"],
        "updatedAt": meta["updatedAt"],
        "pieces": pieces,
        "bytes": bytes,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(seed: i8, dims: usize) -> Packed {
        Packed {
            scale: 0.01 * f32::from(seed),
            values: (0..dims)
                .map(|index| seed.wrapping_add(index as i8))
                .collect(),
        }
    }

    #[test]
    fn vectors_are_added_at_the_end_and_read_back_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let mut vectors = Vectors::default();
        vectors
            .append(
                dir.path(),
                &[([1; 16], packed(3, 8)), ([2; 16], packed(-5, 8))],
            )
            .unwrap();
        vectors
            .append(dir.path(), &[([3; 16], packed(7, 8))])
            .unwrap();
        // The same piece again costs nothing, and a vector of another size is refused.
        vectors
            .append(dir.path(), &[([1; 16], packed(9, 8))])
            .unwrap();
        let error = vectors
            .append(dir.path(), &[([4; 16], packed(1, 9))])
            .unwrap_err();
        assert!(error.contains("another model"), "{error}");
        assert_eq!(vectors.len(), 3);
        let read = Vectors::load(dir.path());
        assert_eq!((read.len(), read.dims()), (3, 8));
        assert_eq!(read.file_len, 16 + 3 * 28);
        for (hash, seed) in [([1u8; 16], 3i8), ([2; 16], -5), ([3; 16], 7)] {
            let (scale, values) = read.get(&hash).unwrap();
            assert_eq!(scale, packed(seed, 8).scale);
            assert_eq!(values, packed(seed, 8).values.as_slice());
        }
        assert!(read.get(&[4; 16]).is_none());
    }

    #[test]
    fn half_a_record_at_the_end_is_written_over_and_a_strange_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let mut vectors = Vectors::default();
        vectors
            .append(dir.path(), &[([1; 16], packed(3, 8))])
            .unwrap();
        let path = dir.path().join(VECTORS);
        let mut bytes = std::fs::read(&path).unwrap();
        bytes.extend_from_slice(&[9; 11]);
        std::fs::write(&path, &bytes).unwrap();
        let mut read = Vectors::load(dir.path());
        assert_eq!((read.len(), read.file_len), (1, 16 + 28));
        read.append(dir.path(), &[([2; 16], packed(4, 8))]).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 16 + 2 * 28);
        assert_eq!(Vectors::load(dir.path()).len(), 2);
        std::fs::write(&path, b"not an index at all, whatever it is").unwrap();
        assert_eq!(Vectors::load(dir.path()).len(), 0);
    }

    fn manifest(hashes: &[u8]) -> Manifest {
        let mut manifest = Manifest::new();
        manifest.insert(
            "src/A.java".into(),
            Arc::new(FileEntry {
                len: 10,
                modified: 20,
                pieces: hashes
                    .iter()
                    .map(|hash| PieceRef {
                        start: 1,
                        end: 9,
                        hash: [*hash; 16],
                        inside: "A".into(),
                        names: vec!["run".into()],
                    })
                    .collect(),
            }),
        );
        manifest
    }

    #[test]
    fn a_manifest_is_read_back_and_a_broken_one_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let saved = manifest(&[1, 2]);
        save_manifest(dir.path(), &root, &saved).unwrap();
        assert_eq!(load_manifest(dir.path(), &root), saved);
        assert!(load_manifest(dir.path(), &dir.path().join("other")).is_empty());
        std::fs::write(manifest_path(dir.path(), &root), b"{").unwrap();
        assert!(load_manifest(dir.path(), &root).is_empty());
    }

    #[test]
    fn only_vectors_a_manifest_still_names_are_kept_and_a_gone_folder_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let (here, there, gone) = (
            dir.path().join("here"),
            dir.path().join("there"),
            dir.path().join("gone"),
        );
        for folder in [&here, &there, &gone] {
            std::fs::create_dir_all(folder).unwrap();
        }
        save_manifest(dir.path(), &there, &manifest(&[3])).unwrap();
        save_manifest(dir.path(), &gone, &manifest(&[4])).unwrap();
        std::fs::remove_dir(&gone).unwrap();
        let mut vectors = Vectors::default();
        let all = (1..=5u8)
            .map(|hash| ([hash; 16], packed(hash as i8, 4)))
            .collect::<Vec<_>>();
        vectors.append(dir.path(), &all).unwrap();
        let live = live_hashes(dir.path(), &here, &manifest(&[1, 2]));
        assert_eq!(live.len(), 3);
        assert!(!manifest_path(dir.path(), &gone).exists());
        assert!(manifest_path(dir.path(), &there).exists());
        vectors.keep_only(dir.path(), &live).unwrap();
        assert_eq!(vectors.len(), 3);
        let read = Vectors::load(dir.path());
        assert_eq!(read.len(), 3);
        assert!(read.has(&[3; 16]) && !read.has(&[4; 16]) && !read.has(&[5; 16]));
        assert_eq!(
            read.get(&[2; 16]).unwrap().1,
            packed(2, 4).values.as_slice()
        );
    }

    #[test]
    fn the_source_is_remembered_and_an_index_describes_itself() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("0123abcd");
        std::fs::create_dir_all(&index).unwrap();
        assert_eq!(source(&index), None);
        save_meta(
            &index,
            "url|model|1",
            "model",
            "acme-j",
            Path::new("/work/acme-j"),
        )
        .unwrap();
        save_meta(
            &index,
            "url|model|1",
            "model",
            "acme-j",
            Path::new("/work/copy"),
        )
        .unwrap();
        assert_eq!(source(&index).as_deref(), Some("url|model|1"));
        let mut vectors = Vectors::default();
        vectors
            .append(&index, &[([1; 16], packed(3, 8)), ([2; 16], packed(4, 8))])
            .unwrap();
        let described = described(&index).unwrap();
        assert_eq!(described["id"], "0123abcd");
        assert_eq!(described["name"], "acme-j");
        assert_eq!(described["pieces"], 2);
        assert_eq!(described["paths"].as_array().unwrap().len(), 2);
        assert!(described["bytes"].as_u64().unwrap() > 16 + 2 * 28);
        std::fs::write(index.join(LOCK), b"").unwrap();
        clear(&index);
        assert!(index.join(LOCK).exists());
        assert_eq!(source(&index), None);
        assert_eq!(Vectors::load(&index).len(), 0);
    }
}
