use super::*;
use std::path::Path;

fn project() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join(".gitignore"), "ignored.txt\nbuild/\n").unwrap();
    std::fs::create_dir_all(root.join("src/nested")).unwrap();
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(root.join("ignored.txt"), "secret\n").unwrap();
    std::fs::write(root.join("build/out.bin"), "x").unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn one() {}\n").unwrap();
    std::fs::write(root.join("src/nested/deep.rs"), "// deep\n").unwrap();
    directory
}

fn names(value: &Value) -> Vec<String> {
    value["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_tree_honours_gitignore() {
    let directory = project();
    let root = directory.path().to_str().unwrap();
    let listing = list(root, "").unwrap();
    let names = names(&listing);
    assert!(names.contains(&"main.rs".to_owned()));
    assert!(names.contains(&"src".to_owned()));
    // Ignored at the root, and inside an ignored folder.
    assert!(!names.contains(&"ignored.txt".to_owned()));
    assert!(!names.contains(&"build".to_owned()));
    assert_eq!(listing["truncated"], false);
}

#[test]
fn a_folder_is_listed_one_level_at_a_time() {
    let directory = project();
    let root = directory.path().to_str().unwrap();
    let listing = list(root, "src").unwrap();
    assert_eq!(
        names(&listing),
        vec!["nested".to_owned(), "lib.rs".to_owned()]
    );
    // Folders sort before files.
    assert_eq!(listing["entries"][0]["isDirectory"], true);
    assert_eq!(listing["entries"][1]["isDirectory"], false);
}

#[test]
fn a_path_outside_the_project_is_refused() {
    let directory = project();
    let root = directory.path().to_str().unwrap();
    assert!(list(root, "../").is_err());
    assert!(read(root, "../outside.txt").is_err());
    // A file that is not a folder is not listed as one.
    assert!(list(root, "main.rs").is_err());
}

#[test]
fn a_file_is_read_exactly_and_binary_is_named() {
    let directory = project();
    let root = directory.path().to_str().unwrap();
    let file = read(root, "src/lib.rs").unwrap();
    assert_eq!(file["content"], "pub fn one() {}\n");
    assert_eq!(file["binary"], false);
    assert_eq!(file["tooLarge"], false);

    std::fs::write(directory.path().join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
    let binary = read(root, "blob.bin").unwrap();
    assert_eq!(binary["binary"], true);
    assert_eq!(binary["content"], "");
}

#[test]
fn a_file_over_the_view_limit_is_refused_with_its_size() {
    let directory = project();
    let root = directory.path().to_str().unwrap();
    let path = directory.path().join("huge.txt");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(MAX_VIEW_BYTES + 1).unwrap();
    drop(file);
    let answer = read(root, "huge.txt").unwrap();
    assert_eq!(answer["tooLarge"], true);
    assert_eq!(answer["limit"], MAX_VIEW_BYTES);
    assert!(answer.get("content").is_none());
}

#[test]
fn the_viewer_reads_utf8_with_a_bom_without_showing_it() {
    let directory = project();
    let root = directory.path().to_str().unwrap();
    std::fs::write(directory.path().join("bom.txt"), b"\xef\xbb\xbfhello").unwrap();
    let answer = read(root, "bom.txt").unwrap();
    assert_eq!(answer["content"], "hello");
    assert_eq!(answer["binary"], false);
}

#[test]
fn resolving_an_absolute_path_stays_inside_the_project() {
    let directory = project();
    let root = directory.path().to_str().unwrap();
    // Absolute paths inside the root are accepted; the answer is project-relative.
    let inside = directory.path().join("src/lib.rs");
    let answer = read(root, inside.to_str().unwrap()).unwrap();
    assert_eq!(answer["path"], "src/lib.rs");
    assert!(Path::new(answer["path"].as_str().unwrap()).is_relative());
}
