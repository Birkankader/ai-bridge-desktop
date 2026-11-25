//! What a project's index keeps on disk, under `<data dir>/code-index/<folder id>/`.
//!
//! - `vectors.bin`: one record a piece, added at the end as pieces are embedded. A piece is known by
//!   the hash of its text, so the same text in another clone or work tree of the project needs no
//!   new vector, and a changed file costs only its changed pieces.
//! - `terms.bin`: the words of each piece for the ranking by words, as 32-bit hashes with how often
//!   the piece holds each, one record a piece by the same hash, added at the end the same way.
//! - `files-<digest of the folder's path>.json`: which pieces each file of one folder has, with the
//!   file's length and modification time, so a later pass reads only the files that changed.
//! - `index.json`: the embedding source the vectors were made with, and the folder's name for the
//!   list in Settings.
//! - `write.lock`: held by the one process that adds to the index.
//!
//! None of these holds source text: a vector, a hash (of a piece or of a word), a path, line numbers
//! and the names of definitions. Everything here can be made again from the project, so a file that cannot be read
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
const TERMS: &str = "terms.bin";
const META: &str = "index.json";
pub(super) const LOCK: &str = "write.lock";
const MAGIC: &[u8; 8] = b"AIBCIDX1";
const TERMS_MAGIC: &[u8; 8] = b"AIBCTRM1";
const HEADER: usize = 16;
pub(super) type Hash = [u8; 16];

/// Writes `bytes` at `at` of the file at `path`, after cutting it there: what lay beyond (half a
/// record a crash left) is written over. A file shorter than its header is begun with `header`.
/// Answers the file's new length.
fn write_at(path: &Path, at: u64, header: &[u8], bytes: &[u8]) -> Result<u64, String> {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| format!("The code index could not be written ({error})."))?;
    let (at, bytes) = if at < header.len() as u64 {
        let mut whole = Vec::with_capacity(header.len() + bytes.len());
        whole.extend_from_slice(header);
        whole.extend_from_slice(bytes);
        (0, whole)
    } else {
        (at, bytes.to_vec())
    };
    let written = (|| -> std::io::Result<()> {
        file.set_len(at)?;
        file.seek(SeekFrom::Start(at))?;
        file.write_all(&bytes)
    })();
    written
        .map(|()| at + bytes.len() as u64)
        .map_err(|error| format!("The code index could not be written ({error})."))
}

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
        let mut header = Vec::with_capacity(HEADER);
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&(self.dims as u32).to_le_bytes());
        header.extend_from_slice(&[0u8; 4]);
        self.file_len = write_at(&dir.join(VECTORS), self.file_len, &header, &out)?;
        Ok(())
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

/// The hash a word is kept as: FNV-1a over its bytes. Two words with one hash count as one word,
/// which over 32 bits is rare enough for a ranking.
pub(super) fn term(word: &str) -> u32 {
    word.bytes().fold(0x811c_9dc5u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// The words of one piece: each word's hash and how often the piece holds it (at most 255), sorted
/// by hash, and how many words it holds in all.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Bag {
    pub(super) words: Vec<(u32, u8)>,
    pub(super) total: u16,
}

impl Bag {
    /// The words of a piece's text, split as the question is (`project_symbols::words`: lower case,
    /// and an identifier into its parts), each counted as often as it comes.
    pub(super) fn of(text: &str) -> Bag {
        let mut counts: HashMap<u32, u32> = HashMap::new();
        let mut total = 0u32;
        for word in crate::native::tools::project_symbols::every_word(text) {
            *counts.entry(term(&word)).or_default() += 1;
            total += 1;
        }
        let mut words = counts
            .into_iter()
            .map(|(hash, count)| (hash, count.min(255) as u8))
            .collect::<Vec<_>>();
        words.sort_unstable_by_key(|(hash, _)| *hash);
        words.truncate(usize::from(u16::MAX));
        Bag {
            words,
            total: total.min(u32::from(u16::MAX)) as u16,
        }
    }
}

/// The words of a project's pieces, in memory: every piece's word hashes in one list, their counts
/// in another, and where each piece's run starts.
#[derive(Default)]
pub(super) struct Terms {
    /// Per piece: where its words start, how many distinct words and how many in all.
    rows: HashMap<Hash, (u32, u16, u16)>,
    hashes: Vec<u32>,
    counts: Vec<u8>,
    /// The bytes of `terms.bin` these were read from or have written.
    pub(super) file_len: u64,
}

impl Terms {
    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(super) fn has(&self, hash: &Hash) -> bool {
        self.rows.contains_key(hash)
    }

    /// A piece's word hashes (sorted), their counts, and its number of words in all.
    pub(super) fn get(&self, hash: &Hash) -> Option<(&[u32], &[u8], u16)> {
        let (start, distinct, total) = *self.rows.get(hash)?;
        let (start, end) = (start as usize, start as usize + usize::from(distinct));
        Some((&self.hashes[start..end], &self.counts[start..end], total))
    }

    fn insert(&mut self, hash: Hash, bag: &Bag) {
        if self.rows.contains_key(&hash) {
            return;
        }
        let start = self.hashes.len() as u32;
        self.rows
            .insert(hash, (start, bag.words.len() as u16, bag.total));
        for (word, count) in &bag.words {
            self.hashes.push(*word);
            self.counts.push(*count);
        }
    }

    fn bytes_of(hash: &Hash, bag: &Bag) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(20 + bag.words.len() * 5);
        bytes.extend_from_slice(hash);
        bytes.extend_from_slice(&bag.total.to_le_bytes());
        bytes.extend_from_slice(&(bag.words.len() as u16).to_le_bytes());
        for (word, count) in &bag.words {
            bytes.extend_from_slice(&word.to_le_bytes());
            bytes.push(*count);
        }
        bytes
    }

    fn header() -> Vec<u8> {
        let mut header = Vec::with_capacity(HEADER);
        header.extend_from_slice(TERMS_MAGIC);
        header.extend_from_slice(&[0u8; 8]);
        header
    }

    /// The words a file holds. A file that is missing or is not one of ours gives none; one that
    /// ends in half a record gives the whole ones, and `file_len` is their end.
    pub(super) fn load(dir: &Path) -> Terms {
        let mut terms = Terms::default();
        let Ok(bytes) = std::fs::read(dir.join(TERMS)) else {
            return terms;
        };
        if bytes.len() < HEADER || &bytes[..8] != TERMS_MAGIC {
            return terms;
        }
        let mut at = HEADER;
        while at + 20 <= bytes.len() {
            let distinct = usize::from(u16::from_le_bytes([bytes[at + 18], bytes[at + 19]]));
            let end = at + 20 + distinct * 5;
            if end > bytes.len() {
                break;
            }
            let mut hash = [0u8; 16];
            hash.copy_from_slice(&bytes[at..at + 16]);
            let total = u16::from_le_bytes([bytes[at + 16], bytes[at + 17]]);
            let words = bytes[at + 20..end]
                .chunks_exact(5)
                .map(|word| {
                    (
                        u32::from_le_bytes([word[0], word[1], word[2], word[3]]),
                        word[4],
                    )
                })
                .collect();
            terms.insert(hash, &Bag { words, total });
            at = end;
        }
        terms.file_len = at as u64;
        terms
    }

    /// Adds the words of pieces to memory and to the end of the file, as [`Vectors::append`] does.
    pub(super) fn append(&mut self, dir: &Path, added: &[(Hash, Bag)]) -> Result<(), String> {
        let mut out = Vec::new();
        for (hash, bag) in added {
            if self.has(hash) {
                continue;
            }
            self.insert(*hash, bag);
            out.extend(Self::bytes_of(hash, bag));
        }
        if out.is_empty() {
            return Ok(());
        }
        self.file_len = write_at(&dir.join(TERMS), self.file_len, &Self::header(), &out)?;
        Ok(())
    }

    /// Writes the file again with only the pieces `live` names, and forgets the rest.
    pub(super) fn keep_only(&mut self, dir: &Path, live: &HashSet<Hash>) -> Result<(), String> {
        let mut kept = Terms::default();
        let mut bytes = Self::header();
        for hash in live {
            let Some((hashes, counts, total)) = self.get(hash) else {
                continue;
            };
            let bag = Bag {
                words: hashes.iter().copied().zip(counts.iter().copied()).collect(),
                total,
            };
            bytes.extend(Self::bytes_of(hash, &bag));
            kept.insert(*hash, &bag);
        }
        atomic_write_bytes(&dir.join(TERMS), &bytes, true)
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

    #[test]
    fn the_words_of_pieces_are_kept_as_hashes_and_read_back_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let bag = Bag::of(
            "File: src/TileCache.java\nvoid evictOldest() { tiles.remove(first); tiles.clear(); }",
        );
        // An identifier is its parts, lower case; a word twice counts twice.
        let tiles = bag
            .words
            .iter()
            .find(|(hash, _)| *hash == term("tiles"))
            .unwrap();
        assert_eq!(tiles.1, 2);
        assert!(bag.words.iter().any(|(hash, _)| *hash == term("evict")));
        assert!(bag.words.windows(2).all(|pair| pair[0].0 < pair[1].0));
        let mut terms = Terms::default();
        terms
            .append(
                dir.path(),
                &[([1; 16], bag.clone()), ([2; 16], Bag::of("upload queue"))],
            )
            .unwrap();
        terms
            .append(dir.path(), &[([1; 16], Bag::of("other"))])
            .unwrap();
        assert_eq!(terms.len(), 2);
        let read = Terms::load(dir.path());
        assert_eq!(read.len(), 2);
        assert_eq!(read.file_len, terms.file_len);
        let (hashes, counts, total) = read.get(&[1; 16]).unwrap();
        assert_eq!(total, bag.total);
        assert_eq!(
            hashes
                .iter()
                .copied()
                .zip(counts.iter().copied())
                .collect::<Vec<_>>(),
            bag.words
        );
        // No text is kept.
        let bytes = std::fs::read(dir.path().join(TERMS)).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("tiles"));
        // Half a record at the end is written over; a strange file holds nothing.
        let mut torn = bytes.clone();
        torn.extend_from_slice(&[7; 30]);
        std::fs::write(dir.path().join(TERMS), &torn).unwrap();
        let mut read = Terms::load(dir.path());
        assert_eq!((read.len(), read.file_len), (2, bytes.len() as u64));
        read.append(dir.path(), &[([3; 16], Bag::of("retry"))])
            .unwrap();
        assert_eq!(Terms::load(dir.path()).len(), 3);
        let live = [[1u8; 16], [3; 16]].into_iter().collect::<HashSet<_>>();
        read.keep_only(dir.path(), &live).unwrap();
        let kept = Terms::load(dir.path());
        assert!(kept.has(&[1; 16]) && kept.has(&[3; 16]) && !kept.has(&[2; 16]));
        std::fs::write(
            dir.path().join(TERMS),
            b"not an index at all, whatever it is",
        )
        .unwrap();
        assert_eq!(Terms::load(dir.path()).len(), 0);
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
