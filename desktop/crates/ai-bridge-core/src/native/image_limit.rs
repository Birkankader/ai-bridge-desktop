//! How many bytes one image of the user may have, asked before anything is sent. A gateway that refuses
//! it answers only after the upload, and a chat keeps its images, so the same refusal would come back on
//! every later request.
use super::{image_mime, MAX_IMAGE_BYTES};
use serde_json::Value;

/// Z.ai's chat completion reference, read 2026-11-02: "Image size limit is under 5M per image" (and
/// "pixels not exceeding 6000*6000"), for the vision request of `glm-5.3-flash`. It does not say MB or
/// MiB, so this is the smaller reading. Nothing here has been tried against the live service.
const GLM_IMAGE_BYTES: usize = 5_000_000;

fn limit_for(model: &str) -> usize {
    let model = model.to_ascii_lowercase();
    if model
        .rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with("glm-"))
    {
        GLM_IMAGE_BYTES
    } else {
        // What the store keeps and the provider view reads; the rest of the app holds it too.
        MAX_IMAGE_BYTES
    }
}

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

/// Refuses an image that is too big for `model`, naming it, before a turn starts or a byte is sent.
pub(crate) fn check_image_sizes(attachments: &[Value], model: &str) -> Result<(), String> {
    let limit = limit_for(model);
    for attachment in attachments.iter().filter(|a| image_mime(a).is_some()) {
        let size = attachment["base64"].as_str().map_or(0, decoded_len);
        if size > limit {
            let name = attachment["fileName"].as_str().unwrap_or("This image");
            return Err(format!(
                "{name} is {}; {model} takes images up to {} each. Make it smaller and send it again.",
                megabytes(size),
                megabytes(limit),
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
    fn glm_has_its_documented_limit_and_other_models_the_one_the_store_keeps() {
        for model in ["GLM-5.3-Flash", "glm-5.3-flash", "company/GLM-5.3-Flash"] {
            assert!(check_image_sizes(&[image(GLM_IMAGE_BYTES)], model).is_ok());
            let error = check_image_sizes(&[image(GLM_IMAGE_BYTES + 1)], model).unwrap_err();
            assert!(
                error.contains("photo.png") && error.contains("5.0 MB"),
                "{error}"
            );
        }
        assert!(check_image_sizes(&[image(GLM_IMAGE_BYTES + 1)], "other").is_ok());
        assert!(check_image_sizes(&[image(MAX_IMAGE_BYTES + 1)], "other").is_err());
    }

    #[test]
    fn a_text_file_is_not_measured_here() {
        let file = json!({"type":"file","absolutePath":"a.txt"});
        assert!(check_image_sizes(&[file], "GLM-5.3-Flash").is_ok());
    }
}
