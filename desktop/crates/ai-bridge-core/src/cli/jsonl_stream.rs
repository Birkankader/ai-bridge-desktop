//! Backpressure at the pipe: line delivery from an async byte source.
//!
//! Ports `backend/src/core/cli-jsonl-stream.ts` and its tests. The rule is the same: at most the
//! current stdout chunk is framed while its recipient is full, no outstanding send per line. The
//! next chunk is not read from the pipe until every line of the current one has been handed over
//! (and awaited), so a slow consumer slows the CLI down through the pipe instead of growing memory.
//! Process death must not overtake a blocked send or the final partial line: at end of input the
//! unterminated last line is delivered before [`pump_lines`] returns.

use super::jsonl_reader::JsonlReader;
use std::future::Future;
use tokio::io::{AsyncRead, AsyncReadExt};

/// Bytes read from the pipe at a time.
pub const READ_CHUNK_BYTES: usize = 64 * 1024;

/// Read `source` to its end and hand every line to `on_line`, awaiting it before going on.
///
/// Returns the read error, if the pipe failed; lines framed before it have been delivered.
pub async fn pump_lines<R, F, Fut>(source: R, on_line: F) -> std::io::Result<()>
where
    R: AsyncRead + Unpin,
    F: FnMut(String) -> Fut,
    Fut: Future<Output = ()>,
{
    pump_lines_in_chunks(source, READ_CHUNK_BYTES, on_line).await
}

/// [`pump_lines`] with an explicit read size (tests use a small one to observe the backpressure).
pub async fn pump_lines_in_chunks<R, F, Fut>(
    mut source: R,
    chunk_bytes: usize,
    mut on_line: F,
) -> std::io::Result<()>
where
    R: AsyncRead + Unpin,
    F: FnMut(String) -> Fut,
    Fut: Future<Output = ()>,
{
    let mut reader = JsonlReader::new();
    let mut buffer = vec![0u8; chunk_bytes.max(1)];
    loop {
        let read = source.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        for line in reader.write(&buffer[..read]) {
            on_line(line).await;
        }
    }
    for line in reader.end() {
        on_line(line).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::io::AsyncWriteExt;
    use tokio::sync::Notify;

    async fn tick() {
        tokio::time::sleep(Duration::from_millis(60)).await;
    }

    #[tokio::test]
    async fn waits_within_one_chunk_and_drains_the_unterminated_final_event_before_finishing() {
        let (mut writer, source) = tokio::io::duplex(1 << 20);
        let gate = Arc::new(Notify::new());
        let received = Arc::new(Mutex::new(Vec::<String>::new()));
        let lines: Vec<String> = (0..200)
            .map(|id| {
                serde_json::json!({ "type": "assistant", "id": id, "text": "Türkçe 🧭" })
                    .to_string()
            })
            .collect();

        let pump = tokio::spawn({
            let gate = gate.clone();
            let received = received.clone();
            async move {
                pump_lines(source, move |line| {
                    let gate = gate.clone();
                    let received = received.clone();
                    async move {
                        let first = {
                            let mut received = received.lock().unwrap();
                            received.push(line);
                            received.len() == 1
                        };
                        if first {
                            gate.notified().await;
                        }
                    }
                })
                .await
            }
        });
        // The last event has no newline, as when the process dies mid-write.
        writer.write_all(lines.join("\n").as_bytes()).await.unwrap();
        drop(writer);
        tick().await;

        assert_eq!(
            received.lock().unwrap().len(),
            1,
            "blocked on the first line"
        );
        assert!(
            !pump.is_finished(),
            "must not finish ahead of a blocked send"
        );
        gate.notify_one();
        pump.await.unwrap().unwrap();
        assert_eq!(*received.lock().unwrap(), lines);
    }

    #[tokio::test]
    async fn leaves_later_chunks_in_the_pipe_until_the_current_send_is_accepted() {
        // A pipe that holds 32 bytes and is read 8 at a time: with the consumer stuck on the
        // first line the writer cannot get its 200 bytes through.
        let (mut writer, source) = tokio::io::duplex(32);
        let gate = Arc::new(Notify::new());
        let received = Arc::new(Mutex::new(Vec::<String>::new()));
        let pump = tokio::spawn({
            let gate = gate.clone();
            let received = received.clone();
            async move {
                pump_lines_in_chunks(source, 8, move |line| {
                    let gate = gate.clone();
                    let received = received.clone();
                    async move {
                        let blocked = line == "first";
                        received.lock().unwrap().push(line);
                        if blocked {
                            gate.notified().await;
                        }
                    }
                })
                .await
            }
        });
        let payload = format!("first\n{}", "second\nthird\n".repeat(15));
        let written = tokio::spawn(async move {
            writer.write_all(payload.as_bytes()).await.unwrap();
            writer.shutdown().await.unwrap();
        });
        tick().await;

        assert_eq!(*received.lock().unwrap(), vec!["first"]);
        assert!(
            !written.is_finished(),
            "the writer is held back by the pipe"
        );
        gate.notify_one();
        written.await.unwrap();
        pump.await.unwrap().unwrap();
        let received = received.lock().unwrap();
        assert_eq!(received.len(), 31);
        assert_eq!(received[1], "second");
        assert_eq!(received[30], "third");
    }

    #[tokio::test]
    async fn retains_utf8_boundaries_across_reads() {
        let (mut writer, source) = tokio::io::duplex(1 << 10);
        let bytes = "first\nÜç 🧭\n".as_bytes().to_vec();
        let received = Arc::new(Mutex::new(Vec::<String>::new()));
        let pump = tokio::spawn({
            let received = received.clone();
            async move {
                // Reads of 3 bytes cut every multi-byte character in half somewhere.
                pump_lines_in_chunks(source, 3, move |line| {
                    let received = received.clone();
                    async move { received.lock().unwrap().push(line) }
                })
                .await
            }
        });
        writer.write_all(&bytes).await.unwrap();
        drop(writer);
        pump.await.unwrap().unwrap();
        assert_eq!(*received.lock().unwrap(), vec!["first", "Üç 🧭"]);
    }

    #[tokio::test]
    async fn delivers_the_lines_framed_before_a_failing_read_is_reported() {
        struct Failing(Vec<u8>);
        impl AsyncRead for Failing {
            fn poll_read(
                mut self: std::pin::Pin<&mut Self>,
                _cx: &mut std::task::Context<'_>,
                buf: &mut tokio::io::ReadBuf<'_>,
            ) -> std::task::Poll<std::io::Result<()>> {
                if self.0.is_empty() {
                    return std::task::Poll::Ready(Err(std::io::Error::other("pipe broke")));
                }
                let data = std::mem::take(&mut self.0);
                buf.put_slice(&data);
                std::task::Poll::Ready(Ok(()))
            }
        }
        let received = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = received.clone();
        let result = pump_lines(Failing(b"one\ntw".to_vec()), move |line| {
            let sink = sink.clone();
            async move { sink.lock().unwrap().push(line) }
        })
        .await;
        assert!(result.is_err());
        assert_eq!(*received.lock().unwrap(), vec!["one"]);
    }
}
