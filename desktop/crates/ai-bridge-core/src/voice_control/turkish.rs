//! The Turkish speech model `ufakzeka-kulak`: smaller than the Whisper models and many times as fast, and it
//! hears everyday Turkish better. It knows no other language and writes foreign names by
//! their sound, so it also says how sure it is, and [`super::speech`] has a Whisper model read the same
//! sound when it is not.
//!
//! The app's helper program runs it (`ai-bridge-agent-tools turkish-speech`), one recording after
//! another over its input and output: nothing listens on a port and no recording is written.

use super::speech::clean;
#[cfg(windows)]
use super::speech::held_by_this_app;
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};

const COMMAND: &str = "turkish-speech";
const START_WITHIN: Duration = Duration::from_secs(40);
const ANSWER_WITHIN: Duration = Duration::from_secs(60);
/// The log probabilities from which a reading counts as sure: of its parts on average, and of the least
/// likely one. Of the Turkish phrases the model read right one in nine falls below, of English speech
/// and of commands said with a foreign accent nearly all.
const SURE_ON_AVERAGE: f64 = -0.12;
const SURE_AT_LEAST: f64 = -0.6;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Heard {
    pub words: String,
    pub sure: bool,
}

/// The running model. A failure ends it: whoever holds it drops it and starts another.
pub(super) struct Ear {
    input: ChildStdin,
    answers: Lines<BufReader<ChildStdout>>,
    pub used: Instant,
    child: Child,
    #[cfg(windows)]
    _job: Option<crate::cli::win_job::Job>,
}

impl Ear {
    pub async fn start(program: &Path, engine: &Path, model: &Path) -> Result<Self, String> {
        let failed = |e: &dyn std::fmt::Display| format!("The speech engine did not start: {e}");
        let mut command = tokio::process::Command::new(program);
        command
            .arg(COMMAND)
            .arg(engine)
            .arg(model)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn().map_err(|e| failed(&e))?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(failed(&"it has no input or output"));
        };
        let mut ear = Self {
            input,
            answers: BufReader::new(output).lines(),
            used: Instant::now(),
            #[cfg(windows)]
            _job: held_by_this_app(&child),
            child,
        };
        ear.answer(START_WITHIN).await?;
        Ok(ear)
    }

    pub fn runs(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
    }

    /// The words of 16-bit samples at 16 kHz.
    pub async fn hear(&mut self, samples: &[u8]) -> Result<Heard, String> {
        let gone = |_| "The speech engine ended.".to_owned();
        let size = (samples.len() as u32).to_le_bytes();
        self.input.write_all(&size).await.map_err(gone)?;
        self.input.write_all(samples).await.map_err(gone)?;
        self.input.flush().await.map_err(gone)?;
        let answer = self.answer(ANSWER_WITHIN).await?;
        self.used = Instant::now();
        Ok(heard(&answer))
    }

    async fn answer(&mut self, within: Duration) -> Result<Value, String> {
        let line = tokio::time::timeout(within, self.answers.next_line())
            .await
            .map_err(|_| "The speech engine did not answer in time.".to_owned())?
            .ok()
            .flatten()
            .ok_or("The speech engine ended.")?;
        let answer: Value = serde_json::from_str(&line)
            .map_err(|_| "The speech engine's answer could not be read.".to_owned())?;
        match answer["error"].as_str() {
            Some(error) => Err(format!("The speech engine could not read it: {error}")),
            None => Ok(answer),
        }
    }
}

fn heard(answer: &Value) -> Heard {
    let likely: Vec<f64> = answer["ys_log_probs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .collect();
    let average = likely.iter().sum::<f64>() / likely.len().max(1) as f64;
    Heard {
        words: clean(answer["text"].as_str().unwrap_or_default()),
        sure: !likely.is_empty()
            && average >= SURE_ON_AVERAGE
            && likely.iter().all(|part| *part >= SURE_AT_LEAST),
    }
}

/// The samples of a WAV recording, when they are what the model takes: 16 bits, 16 kHz, one channel.
pub(super) fn samples(audio: &[u8]) -> Option<&[u8]> {
    let mut rest = audio
        .strip_prefix(b"RIFF")?
        .get(4..)?
        .strip_prefix(b"WAVE")?;
    let mut fits = false;
    loop {
        let (name, size) = (rest.get(..4)?, rest.get(4..8)?);
        let size = u32::from_le_bytes(size.try_into().ok()?) as usize;
        rest = &rest[8..];
        let chunk = &rest[..size.min(rest.len())];
        match name {
            b"fmt " => {
                // PCM and one channel; then the rate; then, behind two sizes, the bits of a sample.
                fits = chunk.get(..4)? == [1, 0, 1, 0]
                    && chunk.get(4..8)? == 16_000u32.to_le_bytes()
                    && chunk.get(14..16)? == [16, 0];
            }
            b"data" => return fits.then_some(chunk),
            _ => {}
        }
        // A chunk of an odd size has one byte behind it.
        rest = rest.get(size.checked_add(size % 2)?..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_reading_is_sure_when_every_part_of_it_is() {
        let sure = |likely: &[f64]| heard(&json!({"text": "Merhaba", "ys_log_probs": likely})).sure;
        assert!(sure(&[-0.001, -0.02, -0.4, -0.01]));
        // One part it guessed, and many it is a little unsure of.
        assert!(!sure(&[
            -0.001, -0.001, -0.7, -0.001, -0.001, -0.001, -0.001
        ]));
        assert!(!sure(&[-0.2, -0.2, -0.1]));
        // No parts at all, or an engine that does not tell.
        assert!(!sure(&[]));
        assert!(!heard(&json!({"text": "Merhaba"})).sure);
        assert_eq!(
            heard(&json!({"text": " Not  defterini aç. "})).words,
            "Not defterini aç."
        );
    }

    /// A recording with this many bits a sample, and `between` its format and its sound.
    fn wav(bits: u8, between: &[u8]) -> Vec<u8> {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(&32_000u32.to_le_bytes());
        wav.extend_from_slice(&[2, 0, bits, 0]);
        wav.extend_from_slice(between);
        wav.extend_from_slice(b"data\x04\0\0\0abcd");
        wav
    }

    #[test]
    fn only_a_recording_the_model_takes_is_given_to_it() {
        assert_eq!(samples(&wav(16, b"")), Some(&b"abcd"[..]));
        // Other programs write more than the sound: here a name of an odd length.
        assert_eq!(
            samples(&wav(16, b"LIST\x03\0\0\0abc\0")),
            Some(&b"abcd"[..])
        );
        // A recording cut short is read as far as it goes.
        let whole = wav(16, b"");
        assert_eq!(samples(&whole[..whole.len() - 2]), Some(&b"ab"[..]));
        for other in [&wav(8, b"")[..], b"", b"webm", &whole[..40]] {
            assert_eq!(samples(other), None);
        }
    }
}
