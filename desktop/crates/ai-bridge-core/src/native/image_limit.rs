//! How many bytes one image of the user may have, asked before anything is sent. A gateway that refuses
//! it answers only after the upload, and a chat keeps its images, so the same refusal would come back on
//! every later request.
use super::{image_mime, MAX_IMAGE_BYTES};
use serde_json::Value;

/// One limit for every model, whatever its name: a gateway may serve any model under any name. It is
/// the strictest one known from a provider (Z.ai, "under 5M per image", read 2026-11-02; it does not
/// say MB or MiB, so this is the smaller reading).
const IMAGE_BYTES: usize = 5_000_000;
// The store keeps what passes here, and the provider view reads it.
const _: () = assert!(IMAGE_BYTES <= MAX_IMAGE_BYTES);

/// The size `base64` decodes to, without decoding it.
fn decoded_len(base64: &str) -> usize {
    let padding = base64
        .bytes()
        .rev()
        .take_while(|byte| *byte == b'=')
        .count();
    (base64.len() / 4 * 3).saturating_sub(padding)
}

fn megabytes(bytes: usize) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

/// Refuses an image that is too big, naming it, before a turn starts or a byte is sent.
pub(crate) fn check_image_sizes(attachments: &[Value]) -> Result<(), String> {
    for attachment in attachments.iter().filter(|a| image_mime(a).is_some()) {
        let size = attachment["base64"].as_str().map_or(0, decoded_len);
        if size > IMAGE_BYTES {
            let name = attachment["fileName"].as_str().unwrap_or("This image");
            return Err(format!(
                "{name} is {}; an image may have up to {}. Make it smaller and send it again.",
                megabytes(size),
                megabytes(IMAGE_BYTES),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use serde_json::json;

    fn image(bytes: usize) -> Value {
        json!({
            "type":"image",
            "fileName":"photo.png",
            "mimeType":"image/png",
            "base64":base64::engine::general_purpose::STANDARD.encode(vec![0u8; bytes]),
        })
    }

    #[test]
    fn the_size_is_the_decoded_size_at_every_padding() {
        for bytes in [1, 2, 3, 4, 5, 1000, 1001, 1002] {
            let attachment = image(bytes);
            assert_eq!(decoded_len(attachment["base64"].as_str().unwrap()), bytes);
        }
    }

    #[test]
    fn an_image_over_the_limit_is_refused_by_name() {
        assert!(check_image_sizes(&[image(IMAGE_BYTES)]).is_ok());
        let error = check_image_sizes(&[image(IMAGE_BYTES + 1)]).unwrap_err();
        assert!(
            error.contains("photo.png") && error.contains("5.0 MB"),
            "{error}"
        );
    }

    #[test]
    fn a_text_file_is_not_measured_here() {
        let file = json!({"type":"file","absolutePath":"a.txt"});
        assert!(check_image_sizes(&[file]).is_ok());
    }
}
