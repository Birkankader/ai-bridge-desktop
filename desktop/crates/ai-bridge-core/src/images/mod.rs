//! Describing images in text for a model that cannot see them (the `textOnlyModels` setting).
//!
//! * [`ocr`] - the text in an image, read with the OCR engine the operating system already has.
//! * [`summary`] - PNG/JPEG/GIF decoding, the pixel analysis and the text description.
//!
//! Both are used by the chat side of images and by the `ai-bridge-agent-tools` servers (a screenshot of
//! the screen or of a page, described in text).

pub mod ocr;
pub mod summary;

pub use ocr::{recognize_text, OcrImage, OcrLine, OcrResult, OcrWord};
pub use summary::{
    analyze_pixels, decode_image, format_analysis, format_summary, image_blocks, summarize_images,
    ImageAnalysis, ImageAttachment, Pixels, SummaryOptions, TextItem,
};
