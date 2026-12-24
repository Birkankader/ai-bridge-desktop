//! `turkish-speech <engine folder> <model folder>`: the Turkish speech model of voice control
//! (`ai_bridge_core::voice_control`), run by the sherpa-onnx libraries the user downloaded.
//!
//! A private protocol between the app and this program: the first line out is `{"ready":true}` or
//! `{"error":"..."}`. Then the app writes one recording after another, each as the number of its bytes
//! (little-endian `u32`) and 16-bit samples at 16 kHz, and reads one line for each: the engine's own
//! JSON (`text`, `ys_log_probs`, ...). It ends with its input. No recording is written anywhere.

#![cfg_attr(not(windows), allow(dead_code))] // The engine is there for Windows alone.

use std::ffi::{c_char, c_void, CStr};
use std::io::{Read, Write};
use std::mem::{offset_of, size_of};
use std::path::Path;

/// Longer than anything the app records at once (a minute).
const MAX_BYTES: usize = 60 * 32_000;
/// This model hears best when the engine is given the sound this much louder (its model card).
const GAIN: f32 = 8.0;

type Text = *const c_char;

/// `SherpaOnnxOfflineRecognizerConfig` of sherpa-onnx 1.13.8 (its `c-api.h`): what this model needs by
/// name, and the settings of other kinds of models as blanks, which all zero leaves unused. The engine
/// is pinned to that version, so the layout cannot change under it.
#[repr(C)]
struct Config {
    sample_rate: i32,
    feature_dim: i32,
    encoder: Text,
    decoder: Text,
    joiner: Text,
    /// `paraformer` to `tdnn`.
    other_models: [u64; 9],
    tokens: Text,
    num_threads: i32,
    debug: i32,
    provider: Text,
    model_type: Text,
    /// `modeling_unit` to `cohere_transcribe`, and `lm_config`.
    more_models: [u64; 49],
    decoding_method: Text,
    /// `max_active_paths` to `hr`.
    rest: [u64; 9],
}

const _: () = {
    assert!(size_of::<Config>() == 608);
    assert!(offset_of!(Config, tokens) == 8 + 96);
    assert!(offset_of!(Config, model_type) == 8 + 120);
    assert!(offset_of!(Config, decoding_method) == 528);
};

/// The functions of the engine this uses, and the model it holds.
struct Engine {
    recognizer: *const c_void,
    create_stream: unsafe extern "C" fn(*const c_void) -> *const c_void,
    destroy_stream: unsafe extern "C" fn(*const c_void),
    accept: unsafe extern "C" fn(*const c_void, i32, *const f32, i32),
    decode: unsafe extern "C" fn(*const c_void, *const c_void),
    result: unsafe extern "C" fn(*const c_void) -> Text,
    destroy_result: unsafe extern "C" fn(Text),
}

#[cfg(windows)]
mod library {
    use std::path::Path;
    use windows::core::{HSTRING, PCSTR};
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    /// Loads one library by its whole path, never from the search path.
    pub fn load(file: &Path) -> Result<HMODULE, String> {
        let from = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
        // SAFETY: a whole path, to a file whose hash the app checked when it was downloaded.
        unsafe { LoadLibraryExW(&HSTRING::from(file), None, from) }
            .map_err(|error| format!("{} could not be loaded: {error}", file.display()))
    }

    /// The address of a function, as `F`.
    ///
    /// # Safety
    /// `F` is the function's own type.
    pub unsafe fn function<F: Copy>(library: HMODULE, name: &std::ffi::CStr) -> Result<F, String> {
        const { assert!(size_of::<F>() == size_of::<usize>()) };
        let found = GetProcAddress(library, PCSTR(name.as_ptr().cast()))
            .ok_or_else(|| format!("The engine has no {name:?}."))?;
        Ok(std::mem::transmute_copy(&found))
    }
}

impl Engine {
    #[cfg(not(windows))]
    fn load(_engine: &Path, _model: &Path) -> Result<Self, String> {
        Err("There is no Turkish speech engine for this system.".into())
    }

    #[cfg(windows)]
    fn load(engine: &Path, model: &Path) -> Result<Self, String> {
        // Windows has an older onnxruntime.dll of its own, which the engine would find first. A library
        // that is loaded already is taken as it is, so this one goes first.
        library::load(&engine.join("onnxruntime.dll"))?;
        let api = library::load(&engine.join("sherpa-onnx-c-api.dll"))?;
        let text = |text: String| std::ffi::CString::new(text).map_err(|e| e.to_string());
        let file = |name: &str| text(model.join(name).to_string_lossy().into_owned());
        let (encoder, decoder, joiner, tokens) = (
            file("encoder.int8.onnx")?,
            file("decoder.int8.onnx")?,
            file("joiner.int8.onnx")?,
            file("tokens.txt")?,
        );
        let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
        let config = Config {
            sample_rate: 16_000,
            feature_dim: 80,
            encoder: encoder.as_ptr(),
            decoder: decoder.as_ptr(),
            joiner: joiner.as_ptr(),
            other_models: [0; 9],
            tokens: tokens.as_ptr(),
            num_threads: threads as i32,
            debug: 0,
            provider: c"cpu".as_ptr(),
            model_type: c"nemo_transducer".as_ptr(),
            more_models: [0; 49],
            decoding_method: c"greedy_search".as_ptr(),
            rest: [0; 9],
        };
        // SAFETY: the types are those of the pinned version's header, and the texts of the
        // configuration live until the engine has read them.
        unsafe {
            let create: unsafe extern "C" fn(*const Config) -> *const c_void =
                library::function(api, c"SherpaOnnxCreateOfflineRecognizer")?;
            let recognizer = create(&config);
            if recognizer.is_null() {
                return Err("The engine could not read the model.".into());
            }
            Ok(Self {
                recognizer,
                create_stream: library::function(api, c"SherpaOnnxCreateOfflineStream")?,
                destroy_stream: library::function(api, c"SherpaOnnxDestroyOfflineStream")?,
                accept: library::function(api, c"SherpaOnnxAcceptWaveformOffline")?,
                decode: library::function(api, c"SherpaOnnxDecodeOfflineStream")?,
                result: library::function(api, c"SherpaOnnxGetOfflineStreamResultAsJson")?,
                destroy_result: library::function(
                    api,
                    c"SherpaOnnxDestroyOfflineStreamResultJson",
                )?,
            })
        }
    }

    /// The engine's JSON for one recording.
    fn hear(&self, samples: &[f32]) -> Result<String, String> {
        // SAFETY: the engine and its functions belong together, the samples outlive the call, and
        // what the engine makes is given back to it once.
        unsafe {
            let stream = (self.create_stream)(self.recognizer);
            if stream.is_null() {
                return Err("The engine took no recording.".into());
            }
            (self.accept)(stream, 16_000, samples.as_ptr(), samples.len() as i32);
            (self.decode)(self.recognizer, stream);
            let result = (self.result)(stream);
            let text = (!result.is_null())
                .then(|| CStr::from_ptr(result).to_string_lossy().into_owned())
                .ok_or_else(|| "The engine gave no words.".to_owned());
            if !result.is_null() {
                (self.destroy_result)(result);
            }
            (self.destroy_stream)(stream);
            text
        }
    }
}

/// 16-bit samples as the engine takes them, louder.
fn louder(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(2)
        .map(|pair| f32::from(i16::from_le_bytes([pair[0], pair[1]])) / 32_768.0 * GAIN)
        .collect()
}

/// Reads recordings until the input ends and writes a line for each.
fn answer(
    mut input: impl Read,
    mut output: impl Write,
    hear: impl Fn(&[f32]) -> Result<String, String>,
) -> std::io::Result<()> {
    loop {
        let mut size = [0; 4];
        match input.read_exact(&mut size) {
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
            read => read?,
        }
        let size = u32::from_le_bytes(size) as usize;
        if size > MAX_BYTES {
            return Err(std::io::Error::other("the recording is too long"));
        }
        let mut recording = vec![0; size];
        input.read_exact(&mut recording)?;
        let line = hear(&louder(&recording))
            .unwrap_or_else(|error| serde_json::json!({ "error": error }).to_string());
        writeln!(output, "{}", line.replace(['\r', '\n'], " "))?;
        output.flush()?;
    }
}

pub fn run(args: &[String]) -> i32 {
    let [engine, model] = args else {
        eprintln!("usage: ai-bridge-agent-tools turkish-speech <engine folder> <model folder>");
        return 2;
    };
    let engine = match Engine::load(Path::new(engine), Path::new(model)) {
        Ok(engine) => {
            println!("{}", serde_json::json!({ "ready": true }));
            engine
        }
        Err(error) => {
            println!("{}", serde_json::json!({ "error": error }));
            return 1;
        }
    };
    let done = answer(std::io::stdin().lock(), std::io::stdout().lock(), |sound| {
        engine.hear(sound)
    });
    i32::from(done.is_err())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(recordings: &[&[u8]]) -> Vec<u8> {
        recordings
            .iter()
            .flat_map(|sound| [&(sound.len() as u32).to_le_bytes(), *sound].concat())
            .collect()
    }

    #[test]
    fn every_recording_gets_one_line_until_the_input_ends() {
        let input = sent(&[&[0, 64, 0, 192], &[], &[1, 0]]);
        let mut out = Vec::new();
        answer(&input[..], &mut out, |sound| match sound {
            [] => Err("no sound".into()),
            _ => Ok(format!("{{\"text\":\"{}\"}}\n", sound.len())),
        })
        .unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "{\"text\":\"2\"} \n{\"error\":\"no sound\"}\n{\"text\":\"1\"} \n"
        );
        assert_eq!(louder(&[0, 64, 0, 192]), [4.0, -4.0]);
    }

    #[test]
    fn a_recording_that_is_too_long_or_cut_short_ends_it() {
        let hear = |_: &[f32]| Ok(String::new());
        let long = ((MAX_BYTES + 1) as u32).to_le_bytes();
        assert!(answer(&long[..], Vec::new(), hear).is_err());
        let short = &sent(&[&[0; 8]])[..9];
        assert!(answer(short, Vec::new(), hear).is_err());
    }

    #[test]
    fn a_folder_without_the_engine_is_told() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Engine::load(dir.path(), dir.path()).is_err());
    }
}
