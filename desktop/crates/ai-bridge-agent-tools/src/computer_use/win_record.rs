//! Windows: a recording of the screen as an MP4 file, through Media Foundation, and a picture of the
//! screen on the clipboard.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{GlobalFree, HANDLE};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSinkWriter, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_H264,
    MFVideoFormat_RGB32, MFVideoInterlace_Progressive, MFSTARTUP_LITE, MF_MT_AVG_BITRATE,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

use super::driver::{fit_inside, DriverResult, Rect, ScreenSize};
use super::win_driver::capture_scaled;

const FRAMES_A_SECOND: u32 = 15;
const BITRATE: u32 = 6_000_000;
/// The device-independent bitmap format of the clipboard.
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

/// The size of a recording: at most 1920x1200, and even, as the encoder needs.
fn frame_size(area: Rect) -> ScreenSize {
    let fit = fit_inside(area.size(), 1920, 1200);
    ScreenSize {
        width: (fit.width / 2 * 2).max(2),
        height: (fit.height / 2 * 2).max(2),
    }
}

fn failed(error: windows::core::Error) -> String {
    format!("The screen could not be recorded: {}", error.message())
}

pub(super) fn record(area: Rect, seconds: f64, file: &Path) -> DriverResult<()> {
    // SAFETY: COM and Media Foundation are set up and torn down here, around everything that uses
    // them.
    unsafe {
        let apartment = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = MFStartup(MF_VERSION, MFSTARTUP_LITE)
            .map_err(failed)
            .and_then(|()| {
                let written = write_frames(area, seconds, file);
                let _ = MFShutdown();
                written
            });
        if apartment {
            CoUninitialize();
        }
        if result.is_err() {
            let _ = std::fs::remove_file(file);
        }
        result
    }
}

const fn pair(high: u32, low: u32) -> u64 {
    ((high as u64) << 32) | low as u64
}

unsafe fn video_type(size: ScreenSize) -> windows::core::Result<IMFMediaType> {
    let kind = MFCreateMediaType()?;
    kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    kind.SetUINT64(
        &MF_MT_FRAME_SIZE,
        pair(size.width as u32, size.height as u32),
    )?;
    kind.SetUINT64(&MF_MT_FRAME_RATE, pair(FRAMES_A_SECOND, 1))?;
    kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
    kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    Ok(kind)
}

unsafe fn write_frames(area: Rect, seconds: f64, file: &Path) -> DriverResult<()> {
    let size = frame_size(area);
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let writer: IMFSinkWriter =
        MFCreateSinkWriterFromURL(PCWSTR(path.as_ptr()), None, None).map_err(failed)?;
    let output = video_type(size).map_err(failed)?;
    output
        .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
        .and_then(|()| output.SetUINT32(&MF_MT_AVG_BITRATE, BITRATE))
        .map_err(failed)?;
    let input = video_type(size).map_err(failed)?;
    input
        .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
        // The rows come from the top down.
        .and_then(|()| input.SetUINT32(&MF_MT_DEFAULT_STRIDE, size.width as u32 * 4))
        .map_err(failed)?;
    let stream = writer.AddStream(&output).map_err(failed)?;
    writer
        .SetInputMediaType(stream, &input, None)
        .and_then(|()| writer.BeginWriting())
        .map_err(failed)?;
    let started = Instant::now();
    let frame_time = Duration::from_secs(1) / FRAMES_A_SECOND;
    let total = (seconds * f64::from(FRAMES_A_SECOND)).round().max(1.0) as u32;
    let mut shown_until = 0i64;
    let mut frame = 0;
    while frame < total {
        let pixels = capture_scaled(area, size)?;
        // A capture slower than the frame rate stands for the frames it took.
        let next = ((started.elapsed().as_secs_f64() * f64::from(FRAMES_A_SECOND)) as u32 + 1)
            .clamp(frame + 1, total);
        let end = i64::from(next) * 10_000_000 / i64::from(FRAMES_A_SECOND);
        write_frame(&writer, stream, &pixels, shown_until, end - shown_until).map_err(failed)?;
        shown_until = end;
        frame = next;
        if let Some(rest) = (frame_time * frame).checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    writer.Finalize().map_err(failed)
}

unsafe fn write_frame(
    writer: &IMFSinkWriter,
    stream: u32,
    pixels: &[u8],
    from: i64,
    lasts: i64,
) -> windows::core::Result<()> {
    let buffer = MFCreateMemoryBuffer(pixels.len() as u32)?;
    let mut memory = std::ptr::null_mut();
    buffer.Lock(&mut memory, None, None)?;
    std::ptr::copy_nonoverlapping(pixels.as_ptr(), memory, pixels.len());
    buffer.Unlock()?;
    buffer.SetCurrentLength(pixels.len() as u32)?;
    let sample = MFCreateSample()?;
    sample.AddBuffer(&buffer)?;
    sample.SetSampleTime(from)?;
    sample.SetSampleDuration(lasts)?;
    writer.WriteSample(stream, &sample)
}

/// A bitmap as the clipboard takes it: its header, then the rows from the bottom up.
fn clipboard_bitmap(bgra: &[u8], width: i32, height: i32) -> Vec<u8> {
    let row = width as usize * 4;
    let mut data = Vec::with_capacity(40 + bgra.len());
    data.extend_from_slice(&40u32.to_le_bytes());
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&32u16.to_le_bytes());
    data.extend_from_slice(&[0; 24]);
    for line in bgra.chunks_exact(row).rev() {
        for pixel in line.chunks_exact(4) {
            data.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    data
}

pub(super) fn copy_picture(bgra: &[u8], width: i32, height: i32) -> DriverResult<()> {
    copy(CF_DIB, &clipboard_bitmap(bgra, width, height))
}

pub(super) fn copy_text(text: &str) -> DriverResult<()> {
    let data: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    copy(CF_UNICODETEXT, &data)
}

/// Puts data of one kind on the clipboard in place of what is there.
fn copy(kind: u32, data: &[u8]) -> DriverResult<()> {
    let failed =
        |error: windows::core::Error| format!("The clipboard did not take it: {}", error.message());
    // SAFETY: the memory is filled within its size, then owned by the clipboard once it takes it,
    // else freed here; the clipboard is closed on every path.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len()).map_err(failed)?;
        let place = GlobalLock(memory);
        if place.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err("The clipboard did not take it: no memory.".to_string());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), place.cast(), data.len());
        let _ = GlobalUnlock(memory);
        // Another program may hold the clipboard for a moment.
        let mut opened = OpenClipboard(None);
        for _ in 0..10 {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
            opened = OpenClipboard(None);
        }
        let put = opened.and_then(|()| {
            let put = EmptyClipboard()
                .and_then(|()| SetClipboardData(kind, Some(HANDLE(memory.0))).map(|_| ()));
            let _ = CloseClipboard();
            put
        });
        if put.is_err() {
            let _ = GlobalFree(Some(memory));
        }
        put.map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_has_even_sides_and_fits_the_encoder() {
        for area in [
            Rect::new(0, 0, 3840, 2160),
            Rect::new(0, 0, 1367, 769),
            Rect::new(0, 0, 1, 1),
        ] {
            let size = frame_size(area);
            assert_eq!((size.width % 2, size.height % 2), (0, 0));
            assert!(size.width <= 1920 && size.height <= 1200 && size.width >= 2);
        }
    }

    #[test]
    fn the_clipboard_takes_the_rows_from_the_bottom_up() {
        let bitmap = clipboard_bitmap(&[1, 1, 1, 0, 2, 2, 2, 0], 1, 2);
        assert_eq!(bitmap.len(), 48);
        assert_eq!(&bitmap[40..], &[2, 2, 2, 255, 1, 1, 1, 255]);
    }
}
