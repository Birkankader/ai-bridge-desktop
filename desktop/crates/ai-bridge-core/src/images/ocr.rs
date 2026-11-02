//! Reads the text in images with the OCR engine the operating system already has, so it runs on the
//! CPU and installs nothing.
//!
//! Ports `backend/src/core/features/image-ocr.ts`:
//!
//! * Windows: `Windows.Media.Ocr` (Windows 10 and 11), called natively through the `windows` crate. The
//!   Node code started PowerShell for it; the host is native now, so nothing is spawned.
//! * macOS: the Vision framework through `osascript` (JavaScript for Automation), as in Node.
//! * Linux: `tesseract`, when it is on PATH, as in Node.
//!
//! Failure is never fatal: an image that could not be read comes back with `error` set, and the
//! description is then made without its text ([`super::summary`]).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

/// A recognized word (or a whole line, when the engine gives no words), in the image's pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrWord {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct OcrLine {
    pub words: Vec<OcrWord>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct OcrResult {
    pub engine: String,
    /// The language the engine read in, when it says.
    pub language: Option<String>,
    pub lines: Vec<OcrLine>,
    pub error: Option<String>,
}

impl OcrResult {
    fn failed(engine: &str, error: impl Into<String>) -> Self {
        Self {
            engine: engine.to_string(),
            language: None,
            lines: Vec::new(),
            error: Some(error.into()),
        }
    }
}

/// An image on disk, with its size (macOS reports boxes as fractions of it).
#[derive(Debug, Clone)]
pub struct OcrImage {
    pub path: PathBuf,
    pub width: usize,
    pub height: usize,
}

const TIMEOUT: Duration = Duration::from_secs(30);

pub const ENGINE_WINDOWS: &str = "Windows OCR";
pub const ENGINE_MAC: &str = "macOS Vision";
pub const ENGINE_TESSERACT: &str = "Tesseract";

/// VNRecognizeTextRequest. Its boxes are fractions of the image with the origin at the bottom-left;
/// they are turned into pixels on our side. The script is the Node one, byte for byte.
const MAC_SCRIPT: &str = r#"
ObjC.import('Foundation');
ObjC.import('Vision');
function run(argv) {
  const results = [];
  for (const path of argv) {
    try {
      const url = $.NSURL.fileURLWithPath(path);
      const handler = $.VNImageRequestHandler.alloc.initWithURLOptions(url, $.NSDictionary.dictionary);
      const request = $.VNRecognizeTextRequest.alloc.init;
      request.recognitionLevel = 0;
      request.usesLanguageCorrection = true;
      if (request.respondsToSelector('setAutomaticallyDetectsLanguage:')) request.automaticallyDetectsLanguage = true;
      if (!handler.performRequestsError($([request]), null)) throw new Error('Vision could not read the image');
      const lines = [];
      const observations = request.results;
      for (let i = 0; i < observations.count; i++) {
        const observation = observations.objectAtIndex(i);
        const box = observation.boundingBox;
        lines.push({
          text: ObjC.unwrap(observation.topCandidates(1).firstObject.string),
          x: box.origin.x, y: 1 - box.origin.y - box.size.height, w: box.size.width, h: box.size.height,
        });
      }
      results.push({ lines });
    } catch (e) {
      results.push({ error: String(e) });
    }
  }
  return JSON.stringify(results);
}
"#;

struct RunResult {
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

/// A program run to the end with a time limit. `NotFound` is told apart because Linux says what to
/// install; `Other` carries the message (cannot start, did not finish in time, ...).
enum RunError {
    NotFound,
    Other(String),
}

async fn run(command: &str, args: &[String]) -> Result<RunResult, RunError> {
    let mut child = Command::new(command)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                RunError::NotFound
            } else {
                RunError::Other(error.to_string())
            }
        })?;
    let mut stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let work = async {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let (a, b) = tokio::join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut err));
        a.and(b).map_err(|e| e.to_string())?;
        let status = child.wait().await.map_err(|e| e.to_string())?;
        Ok::<_, String>(RunResult {
            stdout: String::from_utf8_lossy(&out).into_owned(),
            stderr: String::from_utf8_lossy(&err).into_owned(),
            code: status.code(),
        })
    };
    match tokio::time::timeout(TIMEOUT, work).await {
        Ok(result) => result.map_err(RunError::Other),
        Err(_) => Err(RunError::Other(format!(
            "{command} did not finish within {} seconds",
            TIMEOUT.as_secs()
        ))),
    }
}

fn first_line(text: &str) -> String {
    text.trim().lines().next().unwrap_or("").to_string()
}

fn finite(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .unwrap_or(0.0)
}

/// One word (or line) of an engine's JSON, scaled; `None` when it has no text.
fn to_word(raw: &Value, scale_x: f64, scale_y: f64) -> Option<OcrWord> {
    let text = raw.get("text")?.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    Some(OcrWord {
        text: text.to_string(),
        x: finite(raw.get("x")) * scale_x,
        y: finite(raw.get("y")) * scale_y,
        w: finite(raw.get("w")) * scale_x,
        h: finite(raw.get("h")) * scale_y,
    })
}

// --- macOS -----------------------------------------------------------------

async fn mac_ocr(images: &[OcrImage]) -> Result<Vec<OcrResult>, RunError> {
    let mut args = vec![
        "-l".to_string(),
        "JavaScript".to_string(),
        "-e".to_string(),
        MAC_SCRIPT.to_string(),
    ];
    args.extend(
        images
            .iter()
            .map(|image| image.path.to_string_lossy().into_owned()),
    );
    let out = run("osascript", &args).await?;
    if !out.stdout.trim().starts_with('[') {
        let said = first_line(&out.stderr);
        return Err(RunError::Other(if said.is_empty() {
            "no answer from osascript".to_string()
        } else {
            said
        }));
    }
    let rows: Vec<Value> =
        serde_json::from_str(&out.stdout).map_err(|e| RunError::Other(e.to_string()))?;
    let missing = serde_json::json!({ "error": "no answer for this image" });
    Ok(images
        .iter()
        .enumerate()
        .map(|(index, image)| {
            let row = rows.get(index).unwrap_or(&missing);
            if let Some(error) = row.get("error").and_then(Value::as_str) {
                return OcrResult::failed(ENGINE_MAC, error);
            }
            let lines = row
                .get("lines")
                .and_then(Value::as_array)
                .map(|lines| {
                    lines
                        .iter()
                        .filter_map(|line| to_word(line, image.width as f64, image.height as f64))
                        .map(|word| OcrLine { words: vec![word] })
                        .collect()
                })
                .unwrap_or_default();
            OcrResult {
                engine: ENGINE_MAC.to_string(),
                language: None,
                lines,
                error: None,
            }
        })
        .collect())
}

// --- Linux -----------------------------------------------------------------

/// `tesseract <image> stdout tsv`: one row per word, grouped back into lines.
pub fn parse_tesseract_tsv(tsv: &str) -> Vec<OcrLine> {
    let mut order: Vec<String> = Vec::new();
    let mut lines: std::collections::HashMap<String, Vec<OcrWord>> =
        std::collections::HashMap::new();
    for row in tsv.split('\n').skip(1) {
        let cells: Vec<&str> = row.split('\t').collect();
        if cells.len() < 12 || cells[0] != "5" || number(cells[10]) < 0.0 {
            continue;
        }
        let text = cells[11..].join("\t");
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let key = cells[1..5].join(".");
        if !lines.contains_key(&key) {
            order.push(key.clone());
        }
        lines.entry(key).or_default().push(OcrWord {
            text: text.to_string(),
            x: number(cells[6]),
            y: number(cells[7]),
            w: number(cells[8]),
            h: number(cells[9]),
        });
    }
    order
        .into_iter()
        .filter_map(|key| lines.remove(&key))
        .map(|words| OcrLine { words })
        .collect()
}

/// JavaScript's `Number(cell)` for a TSV cell: blank is 0, junk is NaN (which is not below zero).
fn number(cell: &str) -> f64 {
    let trimmed = cell.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    trimmed.parse().unwrap_or(f64::NAN)
}

async fn tesseract_ocr(images: &[OcrImage]) -> Result<Vec<OcrResult>, RunError> {
    let mut results = Vec::new();
    for image in images {
        let args = vec![
            image.path.to_string_lossy().into_owned(),
            "stdout".to_string(),
            "tsv".to_string(),
        ];
        let out = run("tesseract", &args).await?;
        results.push(if out.code == Some(0) {
            OcrResult {
                engine: ENGINE_TESSERACT.to_string(),
                language: None,
                lines: parse_tesseract_tsv(&out.stdout),
                error: None,
            }
        } else {
            let said = first_line(&out.stderr);
            OcrResult::failed(
                ENGINE_TESSERACT,
                if said.is_empty() {
                    format!(
                        "tesseract exited with code {}",
                        out.code.map_or("?".to_string(), |c| c.to_string())
                    )
                } else {
                    said
                },
            )
        });
    }
    Ok(results)
}

// --- Windows ---------------------------------------------------------------

#[cfg(windows)]
mod windows_engine {
    //! `Windows.Media.Ocr`, as the PowerShell script of the Node code drove it. The user's own languages
    //! come first; when none of them has an OCR pack installed, any installed one is better than
    //! nothing. Small UI text reads better, and its boxes come out tighter, at twice the size, so the
    //! image is scaled up for recognition and the boxes scaled back.

    use super::{OcrImage, OcrLine, OcrResult, OcrWord, ENGINE_WINDOWS};
    use windows::core::HSTRING;
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    };
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};
    use windows::Win32::System::Com::CoIncrementMTAUsage;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    /// The `windows` crate caches each activation factory in a static for the life of the process.
    /// When a process's last multithreaded apartment goes away COM may unload the DLL behind those
    /// factories, and the next call through the cached pointer takes the whole process down. This
    /// holds the apartment open until the process ends, without a thread of its own; the cookie
    /// that could release it is dropped on purpose.
    fn keep_the_apartment_open() {
        static KEEP: std::sync::Once = std::sync::Once::new();
        // SAFETY: takes no pointers; a failure only leaves things as they were.
        KEEP.call_once(|| {
            let _ = unsafe { CoIncrementMTAUsage() };
        });
    }

    fn create_engine() -> Option<OcrEngine> {
        if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
            return Some(engine);
        }
        let languages = OcrEngine::AvailableRecognizerLanguages().ok()?;
        for index in 0..languages.Size().ok()? {
            let Ok(language) = languages.GetAt(index) else {
                continue;
            };
            if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&language) {
                return Some(engine);
            }
        }
        None
    }

    fn read_one(
        engine: &OcrEngine,
        image: &OcrImage,
    ) -> windows::core::Result<(String, Vec<OcrLine>)> {
        let path = HSTRING::from(image.path.as_os_str());
        let file = StorageFile::GetFileFromPathAsync(&path)?.get()?;
        let stream = file.OpenAsync(FileAccessMode::Read)?.get()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        let scale = f64::min(
            2.0,
            f64::from(OcrEngine::MaxImageDimension()?) / f64::from(w.max(h).max(1)),
        );
        let transform = BitmapTransform::new()?;
        // .NET's Math.Round, which the PowerShell script used, rounds halves to even.
        transform.SetScaledWidth((f64::from(w) * scale).round_ties_even() as u32)?;
        transform.SetScaledHeight((f64::from(h) * scale).round_ties_even() as u32)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let bitmap = decoder
            .GetSoftwareBitmapTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .get()?;
        let result = engine.RecognizeAsync(&bitmap)?.get()?;
        let language = engine.RecognizerLanguage()?.LanguageTag()?.to_string();
        let mut lines = Vec::new();
        let ocr_lines = result.Lines()?;
        for i in 0..ocr_lines.Size()? {
            let mut words = Vec::new();
            let ocr_words = ocr_lines.GetAt(i)?.Words()?;
            for j in 0..ocr_words.Size()? {
                let word = ocr_words.GetAt(j)?;
                let text = word.Text()?.to_string();
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                let b = word.BoundingRect()?;
                words.push(OcrWord {
                    text: text.to_string(),
                    x: f64::from(b.X) / scale,
                    y: f64::from(b.Y) / scale,
                    w: f64::from(b.Width) / scale,
                    h: f64::from(b.Height) / scale,
                });
            }
            if !words.is_empty() {
                lines.push(OcrLine { words });
            }
        }
        Ok((language, lines))
    }

    /// Blocking: runs on a thread of its own (the caller uses `spawn_blocking`).
    pub fn recognize(images: &[OcrImage]) -> Vec<OcrResult> {
        keep_the_apartment_open();
        // Joins the process-wide multithreaded apartment; an error only says the thread already has one.
        // SAFETY: plain COM/WinRT initialization of the calling thread.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let engine = create_engine();
        images
            .iter()
            .map(|image| {
                let Some(engine) = &engine else {
                    return OcrResult::failed(
                        ENGINE_WINDOWS,
                        "No OCR language is installed in Windows.",
                    );
                };
                match read_one(engine, image) {
                    Ok((language, lines)) => OcrResult {
                        engine: ENGINE_WINDOWS.to_string(),
                        language: Some(language),
                        lines,
                        error: None,
                    },
                    Err(error) => OcrResult::failed(ENGINE_WINDOWS, error.message()),
                }
            })
            .collect()
    }
}

#[cfg(windows)]
async fn windows_ocr(images: &[OcrImage]) -> Result<Vec<OcrResult>, RunError> {
    let images = images.to_vec();
    let work = tokio::task::spawn_blocking(move || windows_engine::recognize(&images));
    match tokio::time::timeout(TIMEOUT, work).await {
        Ok(Ok(results)) => Ok(results),
        Ok(Err(error)) => Err(RunError::Other(error.to_string())),
        Err(_) => Err(RunError::Other(format!(
            "Windows OCR did not finish within {} seconds",
            TIMEOUT.as_secs()
        ))),
    }
}

#[cfg(not(windows))]
async fn windows_ocr(_images: &[OcrImage]) -> Result<Vec<OcrResult>, RunError> {
    Err(RunError::Other(
        "Windows OCR is only available on Windows".to_string(),
    ))
}

/// The text in each image, in the same order; an image that could not be read has `error` set.
pub async fn recognize_text(images: &[OcrImage]) -> Vec<OcrResult> {
    if images.is_empty() {
        return Vec::new();
    }
    let engine = if cfg!(windows) {
        ENGINE_WINDOWS
    } else if cfg!(target_os = "macos") {
        ENGINE_MAC
    } else {
        ENGINE_TESSERACT
    };
    let read = if cfg!(windows) {
        windows_ocr(images).await
    } else if cfg!(target_os = "macos") {
        mac_ocr(images).await
    } else {
        tesseract_ocr(images).await
    };
    match read {
        Ok(results) => results,
        Err(error) => {
            let message = match error {
                RunError::NotFound if engine == ENGINE_TESSERACT => {
                    "no OCR engine found (install tesseract to read text in images)".to_string()
                }
                RunError::NotFound => "the OCR program was not found".to_string(),
                RunError::Other(message) => message,
            };
            images
                .iter()
                .map(|_| OcrResult::failed(engine, message.clone()))
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_tesseract_word_rows_into_lines() {
        let tsv = [
            "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext",
            "4\t1\t1\t1\t1\t0\t10\t5\t70\t12\t-1\t",
            "5\t1\t1\t1\t1\t1\t10\t5\t30\t12\t96\tFile",
            "5\t1\t1\t1\t1\t2\t44\t5\t36\t12\t95\tname",
            "5\t1\t1\t1\t2\t1\t10\t30\t40\t12\t91\tSave",
        ]
        .join("\n");
        let parsed = parse_tesseract_tsv(&tsv);
        let lines: Vec<String> = parsed
            .iter()
            .map(|line| {
                line.words
                    .iter()
                    .map(|word| word.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        assert_eq!(lines, ["File name", "Save"]);
        let second = &parsed[0].words[1];
        assert_eq!(
            (second.x, second.y, second.w, second.h),
            (44.0, 5.0, 36.0, 12.0)
        );
    }

    #[test]
    fn skips_rows_below_zero_confidence_and_short_rows() {
        let tsv = "header\n5\t1\t1\t1\t1\t1\t1\t2\t3\t4\t-1\tjunk\n5\t1\t1\t1\n5\t1\t1\t1\t1\t1\t1\t2\t3\t4\t80\t \n";
        assert!(parse_tesseract_tsv(tsv).is_empty());
    }

    #[test]
    fn a_word_is_trimmed_and_scaled_and_a_blank_one_dropped() {
        let word = to_word(
            &serde_json::json!({"text": "  Hi ", "x": 0.5, "y": 0.25, "w": 0.1, "h": 0.2}),
            200.0,
            100.0,
        )
        .unwrap();
        assert_eq!(
            word,
            OcrWord {
                text: "Hi".into(),
                x: 100.0,
                y: 25.0,
                w: 20.0,
                h: 20.0
            }
        );
        assert!(to_word(&serde_json::json!({"text": "   "}), 1.0, 1.0).is_none());
        assert!(to_word(&serde_json::json!({"x": 1}), 1.0, 1.0).is_none());
        // A missing or non-numeric coordinate reads as 0.
        let odd = to_word(&serde_json::json!({"text": "a", "x": "1"}), 2.0, 2.0).unwrap();
        assert_eq!((odd.x, odd.y), (0.0, 0.0));
    }

    #[tokio::test]
    async fn no_images_need_no_engine() {
        assert!(recognize_text(&[]).await.is_empty());
    }

    #[tokio::test]
    async fn a_missing_file_is_an_error_on_that_image_and_never_a_panic() {
        let image = OcrImage {
            path: std::env::temp_dir().join("ai-bridge-no-such-image.png"),
            width: 10,
            height: 10,
        };
        let results = recognize_text(&[image]).await;
        assert_eq!(results.len(), 1);
        assert!(results[0].error.is_some(), "{:?}", results[0]);
        assert!(results[0].lines.is_empty());
    }

    /// 5x7 block letters, scaled up and drawn black on white: enough for an OCR engine to read, with
    /// no font renderer in the tests.
    #[cfg(windows)]
    fn block_letters(text: &str) -> image::RgbaImage {
        fn glyph(c: char) -> [&'static str; 7] {
            match c {
                'H' => [
                    "X...X", "X...X", "X...X", "XXXXX", "X...X", "X...X", "X...X",
                ],
                'E' => [
                    "XXXXX", "X....", "X....", "XXXX.", "X....", "X....", "XXXXX",
                ],
                'L' => [
                    "X....", "X....", "X....", "X....", "X....", "X....", "XXXXX",
                ],
                'O' => [
                    ".XXX.", "X...X", "X...X", "X...X", "X...X", "X...X", ".XXX.",
                ],
                _ => ["....."; 7],
            }
        }
        let scale = 9u32;
        let (cell_w, margin) = (6 * scale, 4 * scale);
        let width = margin * 2 + cell_w * text.len() as u32;
        let height = margin * 2 + 7 * scale;
        let mut img =
            image::RgbaImage::from_pixel(width, height, image::Rgba([255, 255, 255, 255]));
        for (i, c) in text.chars().enumerate() {
            for (row, line) in glyph(c).iter().enumerate() {
                for (col, cell) in line.chars().enumerate() {
                    if cell != 'X' {
                        continue;
                    }
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let x = margin + i as u32 * cell_w + col as u32 * scale + dx;
                            let y = margin + row as u32 * scale + dy;
                            img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
                        }
                    }
                }
            }
        }
        img
    }

    /// The OCR engine's factory is cached for the life of the process, so it has to outlive the thread
    /// that first asked for it. Each read here runs on a thread that ends, as a blocking task's does.
    #[cfg(windows)]
    #[test]
    fn the_engine_can_be_used_again_after_the_thread_that_first_used_it_ended() {
        let image = OcrImage {
            path: std::env::temp_dir().join("ai-bridge-no-such-image.png"),
            width: 10,
            height: 10,
        };
        for _ in 0..3 {
            let image = image.clone();
            let results = std::thread::spawn(move || windows_engine::recognize(&[image]))
                .join()
                .unwrap();
            assert!(results[0].error.is_some(), "{:?}", results[0]);
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// The real Windows engine on a picture drawn in memory: it reads a file this test writes, never the
    /// screen. Skipped when the machine has no OCR language pack.
    #[cfg(windows)]
    #[tokio::test]
    async fn the_windows_engine_reads_block_letters() {
        let dir = std::env::temp_dir().join(format!("ai-bridge-ocr-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hello.png");
        let img = block_letters("HELLO");
        img.save(&path).unwrap();
        let results = recognize_text(&[OcrImage {
            path,
            width: img.width() as usize,
            height: img.height() as usize,
        }])
        .await;
        let _ = std::fs::remove_dir_all(&dir);
        let result = &results[0];
        if let Some(error) = &result.error {
            eprintln!("skipped: Windows OCR is not available here ({error})");
            return;
        }
        assert_eq!(result.engine, "Windows OCR");
        assert!(result.language.is_some());
        let text: String = result
            .lines
            .iter()
            .flat_map(|l| l.words.iter().map(|w| w.text.as_str()))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.to_uppercase().contains("HELLO"), "read {text:?}");
        // Boxes are in the original image's pixels, not the scaled-up copy the engine read.
        let word = &result.lines[0].words[0];
        assert!(
            word.x >= 0.0 && word.x + word.w <= img.width() as f64 + 2.0,
            "{word:?}"
        );
        assert!(
            word.y >= 0.0 && word.y + word.h <= img.height() as f64 + 2.0,
            "{word:?}"
        );
    }
}
