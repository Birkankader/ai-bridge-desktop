//! The three documented live protocols, spoken over one WebSocket: OpenAI's Realtime API, the older
//! shape of it that Qwen's Omni Realtime takes, and Google's Gemini Live. What [`super::live`] says
//! goes in here as [`Piece`]s and what the server answers comes out as [`Heard`], so nothing else
//! knows which of them is on the line. No socket and no clock: only the words of the protocols.

use super::mind::Used;
use serde_json::{json, Value};

/// What the bar's microphone gives: 16-bit samples, 16,000 a second.
pub const HEARD_RATE: u32 = 16_000;
/// What the bar plays, and what all three answer with.
pub const SPOKEN_RATE: u32 = 24_000;
/// Errors about these are the app's own tidying up, never the reply's.
const QUIET: &str = "quiet";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wire {
    OpenAi,
    Qwen,
    Gemini,
}

/// What a connection begins with.
pub struct Setup<'a> {
    pub model: &'a str,
    pub instructions: &'a str,
    /// In the shape of Chat Completions.
    pub tools: &'a [Value],
    /// Whether it answers aloud.
    pub speaks: bool,
    /// The model that writes down what the user says, where the protocol asks for one.
    pub transcriber: Option<&'a str>,
}

/// Something for the model, in the order it is said.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// Words, and a picture (a data URL). `look` when it shows the screen: a newer one replaces it.
    Say {
        text: String,
        picture: Option<String>,
        look: bool,
    },
    /// The user's voice, base64; `None` when it is on the line already.
    Voice(Option<String>),
    /// What a call came to.
    Result {
        id: String,
        name: String,
        text: String,
    },
}

/// Something of the model, or about it.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// The next words of the answer, written or as it speaks them.
    Text(String),
    /// The next of its voice, base64.
    Sound(String),
    CallBegins {
        at: u64,
        id: String,
        name: String,
    },
    CallGoesOn {
        at: u64,
        piece: String,
    },
    Call {
        at: u64,
        id: String,
        name: String,
        arguments: String,
    },
    /// What the user was heard to say; the next words of it.
    User(String),
    Used(Used),
    Done,
    /// The reply ended because it was told to.
    Interrupted,
    Failed(String),
}

/// What must be known between two turns.
#[derive(Debug, Default)]
pub struct Said {
    /// The user's voice (or an activity around it) is on the line and not closed yet.
    pub open: bool,
    looks: u64,
    look: Option<String>,
}

fn data_url(url: &str) -> Option<(&str, &str)> {
    url.strip_prefix("data:")?.split_once(";base64,")
}

/// 16,000 samples a second as 24,000: each two become three, on the line between them.
fn faster(pcm: &[u8]) -> Vec<u8> {
    let samples: Vec<i32> = pcm
        .chunks_exact(2)
        .map(|b| i32::from(i16::from_le_bytes([b[0], b[1]])))
        .collect();
    let mut out = Vec::with_capacity(pcm.len() * 3 / 2 + 4);
    for at in 0..samples.len() * 3 / 2 {
        let (whole, part) = (at * 2 / 3, (at * 2 % 3) as i32);
        let here = samples[whole];
        let next = samples.get(whole + 1).copied().unwrap_or(here);
        let value = here + (next - here) * part / 3;
        out.extend_from_slice(&(value as i16).to_le_bytes());
    }
    out
}

fn encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn decode(text: &str) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .unwrap_or_default()
}

/// Google's schemas know no `additionalProperties`, and an object there must name a property.
fn for_gemini(schema: &Value) -> Value {
    match schema {
        Value::Object(all) => all
            .iter()
            .filter(|(key, _)| key.as_str() != "additionalProperties")
            .map(|(key, value)| (key.clone(), for_gemini(value)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Value::Array(all) => all.iter().map(for_gemini).collect(),
        other => other.clone(),
    }
}

impl Wire {
    /// The protocol and the address beside a profile's chat endpoint: always the same host, which is
    /// the only one its key goes to.
    pub fn beside(endpoint: &str, model: &str) -> Option<(Self, reqwest::Url)> {
        let base = endpoint
            .strip_suffix("/chat/completions")
            .or_else(|| endpoint.strip_suffix("/messages"))?;
        let mut url = reqwest::Url::parse(base).ok()?;
        url.set_query(None);
        let path = url.path().trim_end_matches('/').to_owned();
        if let Some(before) = path.strip_suffix("/v1beta/openai") {
            url.set_path(&format!("{before}/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"));
            return Some((Self::Gemini, url));
        }
        let wire = match path.strip_suffix("/compatible-mode/v1") {
            Some(before) => {
                url.set_path(&format!("{before}/api-ws/v1/realtime"));
                Self::Qwen
            }
            None => {
                url.set_path(&format!("{path}/realtime"));
                Self::OpenAi
            }
        };
        url.query_pairs_mut().append_pair("model", model);
        Some((wire, url))
    }

    /// The header the key goes in.
    pub fn credential(self, key: &str) -> (&'static str, String) {
        match self {
            Self::Gemini => ("x-goog-api-key", key.to_owned()),
            Self::OpenAi | Self::Qwen => ("authorization", format!("Bearer {key}")),
        }
    }

    pub fn setup(self, with: &Setup) -> Value {
        let functions = || with.tools.iter().map(|tool| &tool["function"]);
        match self {
            Self::OpenAi => {
                let format = json!({ "type": "audio/pcm", "rate": SPOKEN_RATE });
                json!({ "type": "session.update", "session": {
                    "type": "realtime",
                    "instructions": with.instructions,
                    "output_modalities": [if with.speaks { "audio" } else { "text" }],
                    "audio": {
                        "input": {
                            "format": format,
                            // The bar decides when the user is done.
                            "turn_detection": null,
                            "transcription": with.transcriber.map(|model| json!({ "model": model })),
                        },
                        "output": { "format": format },
                    },
                    "tools": self.flat(with.tools),
                    "tool_choice": "auto",
                } })
            }
            Self::Qwen => json!({ "type": "session.update", "session": {
                "instructions": with.instructions,
                "modalities": if with.speaks { json!(["text", "audio"]) } else { json!(["text"]) },
                "input_audio_format": "pcm16",
                "output_audio_format": "pcm16",
                "turn_detection": null,
                "input_audio_transcription": with.transcriber.map(|model| json!({ "model": model })),
                "tools": self.flat(with.tools),
                "tool_choice": "auto",
            } }),
            Self::Gemini => {
                let declared: Vec<Value> = functions()
                    .map(|function| {
                        let mut one = json!({ "name": function["name"], "description": function["description"] });
                        let named = function["parameters"]["properties"].as_object();
                        if named.is_some_and(|all| !all.is_empty()) {
                            one["parameters"] = for_gemini(&function["parameters"]);
                        }
                        one
                    })
                    .collect();
                json!({ "setup": {
                    "model": format!("models/{}", with.model.trim_start_matches("models/")),
                    // Its live models only speak; what must not be heard is thrown away here.
                    "generationConfig": { "responseModalities": ["AUDIO"] },
                    "systemInstruction": { "parts": [{ "text": with.instructions }] },
                    "tools": [{ "functionDeclarations": declared }],
                    "realtimeInputConfig": {
                        "automaticActivityDetection": { "disabled": true },
                        "turnCoverage": "TURN_INCLUDES_ALL_INPUT",
                    },
                    "inputAudioTranscription": {},
                    "outputAudioTranscription": {},
                    // Without it a line with sound and pictures ends after two minutes.
                    "contextWindowCompression": { "slidingWindow": {} },
                } })
            }
        }
    }

    fn flat(self, tools: &[Value]) -> Vec<Value> {
        tools
            .iter()
            .map(|tool| {
                let mut one = tool["function"].clone();
                one["type"] = json!("function");
                one
            })
            .collect()
    }

    /// Whether nothing may be said before the server answered the setup.
    pub fn waits(self) -> bool {
        self == Self::Gemini
    }

    pub fn ready(self, event: &Value) -> bool {
        !event["setupComplete"].is_null()
    }

    /// More of the user's voice, as they speak.
    pub fn voice(self, said: &mut Said, pcm: &[u8]) -> Vec<Value> {
        let opens = !std::mem::replace(&mut said.open, true);
        match self {
            Self::OpenAi => {
                vec![json!({ "type": "input_audio_buffer.append", "audio": encode(&faster(pcm)) })]
            }
            Self::Qwen => {
                vec![json!({ "type": "input_audio_buffer.append", "audio": encode(pcm) })]
            }
            Self::Gemini => {
                let audio = json!({ "mimeType": format!("audio/pcm;rate={HEARD_RATE}"), "data": encode(pcm) });
                let mut frames = vec![json!({ "realtimeInput": { "audio": audio } })];
                if opens {
                    frames.insert(0, json!({ "realtimeInput": { "activityStart": {} } }));
                }
                frames
            }
        }
    }

    /// The screen while the user still speaks.
    pub fn glance(self, said: &mut Said, text: &str, picture: Option<&str>) -> Vec<Value> {
        match self {
            Self::OpenAi => vec![message(None, text, picture)],
            // It takes a picture only after some sound.
            Self::Qwen => {
                let mut frames = vec![message(None, text, None)];
                frames.extend(picture.filter(|_| said.open).and_then(image));
                frames
            }
            Self::Gemini => {
                let mut frames = Vec::new();
                if !std::mem::replace(&mut said.open, true) {
                    frames.push(json!({ "realtimeInput": { "activityStart": {} } }));
                }
                frames.extend(picture.and_then(video));
                frames.push(json!({ "realtimeInput": { "text": text } }));
                frames
            }
        }
    }

    /// Everything said before the model's next answer, and the word to give it.
    pub fn turn(self, said: &mut Said, pieces: &[Piece]) -> Vec<Value> {
        match self {
            Self::OpenAi | Self::Qwen => self.items(said, pieces),
            Self::Gemini => parts(said, pieces),
        }
    }

    fn items(self, said: &mut Said, pieces: &[Piece]) -> Vec<Value> {
        let mut frames = Vec::new();
        for piece in pieces {
            match piece {
                Piece::Voice(sound) => {
                    if let Some(sound) = sound {
                        frames.push(json!({ "type": "input_audio_buffer.clear", "event_id": format!("{QUIET}-clear") }));
                        frames.extend(self.voice(said, &decode(sound)));
                    }
                    if self == Self::Qwen {
                        // The picture of this turn belongs to its sound.
                        frames.extend(newest_picture(pieces).and_then(image));
                    }
                    frames.push(json!({ "type": "input_audio_buffer.commit" }));
                    said.open = false;
                }
                Piece::Result { id, text, .. } => frames.push(json!({
                    "type": "conversation.item.create",
                    "item": { "type": "function_call_output", "call_id": id, "output": text },
                })),
                Piece::Say {
                    text,
                    picture,
                    look,
                } => {
                    let mut name = None;
                    if *look && self == Self::OpenAi {
                        if let Some(old) = said.look.take() {
                            // An old screen misleads, and is paid for again with every answer.
                            frames.push(json!({ "type": "conversation.item.delete", "item_id": old, "event_id": format!("{QUIET}-look") }));
                        }
                        said.looks += 1;
                        said.look = Some(format!("look_{}", said.looks));
                        name = said.look.as_deref();
                    }
                    let shown = picture.as_deref().filter(|_| self == Self::OpenAi);
                    frames.push(message(name, text, shown));
                }
            }
        }
        let has_voice = pieces.iter().any(|piece| matches!(piece, Piece::Voice(_)));
        if self == Self::Qwen && !has_voice {
            if let Some(picture) = newest_picture(pieces).and_then(image) {
                // It takes a picture only with sound: a fifth of a second of silence.
                let silence = vec![0; HEARD_RATE as usize * 2 / 5];
                frames.push(
                    json!({ "type": "input_audio_buffer.append", "audio": encode(&silence) }),
                );
                frames.push(picture);
                frames.push(json!({ "type": "input_audio_buffer.commit" }));
            }
        }
        frames.push(json!({ "type": "response.create" }));
        frames
    }

    /// Ends the answer that is on its way.
    pub fn interrupt(self, said: &mut Said) -> Vec<Value> {
        match self {
            Self::OpenAi | Self::Qwen => {
                vec![json!({ "type": "response.cancel", "event_id": format!("{QUIET}-cancel") })]
            }
            // The user speaking is what interrupts it; what comes next is said within that.
            Self::Gemini if said.open => Vec::new(),
            Self::Gemini => {
                said.open = true;
                vec![json!({ "realtimeInput": { "activityStart": {} } })]
            }
        }
    }

    pub fn read(self, event: &Value) -> Vec<Heard> {
        match self {
            Self::OpenAi | Self::Qwen => read_items(event),
            Self::Gemini => read_parts(event),
        }
    }
}

fn message(name: Option<&str>, text: &str, picture: Option<&str>) -> Value {
    let mut content = vec![json!({ "type": "input_text", "text": text })];
    if let Some(url) = picture {
        content.push(json!({ "type": "input_image", "image_url": url }));
    }
    let mut item = json!({ "type": "message", "role": "user", "content": content });
    if let Some(name) = name {
        item["id"] = json!(name);
    }
    json!({ "type": "conversation.item.create", "item": item })
}

fn image(picture: &str) -> Option<Value> {
    let (_, data) = data_url(picture)?;
    Some(json!({ "type": "input_image_buffer.append", "image": data }))
}

fn video(picture: &str) -> Option<Value> {
    let (mime, data) = data_url(picture)?;
    Some(json!({ "realtimeInput": { "video": { "mimeType": mime, "data": data } } }))
}

fn newest_picture(pieces: &[Piece]) -> Option<&str> {
    pieces.iter().rev().find_map(|piece| match piece {
        Piece::Say { picture, .. } => picture.as_deref(),
        _ => None,
    })
}

/// A turn of Gemini Live. Results of calls make it go on by themselves, so what else there is to say
/// goes with the last of them; without any, it is said within an activity of the user.
fn parts(said: &mut Said, pieces: &[Piece]) -> Vec<Value> {
    let mut frames = Vec::new();
    let mut results = Vec::new();
    let mut words = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Voice(Some(sound)) => frames.extend(Wire::Gemini.voice(said, &decode(sound))),
            Piece::Voice(None) => {}
            Piece::Result { id, name, text } => results.push(json!({
                "id": id, "name": name, "response": { "result": text },
            })),
            Piece::Say { text, .. } => words.push(text.as_str()),
        }
    }
    let picture = newest_picture(pieces).and_then(video);
    let words = words.join("\n");
    match results.last_mut() {
        Some(last) if !said.open => {
            last["response"]["then"] = json!(words);
            frames.extend(picture);
            frames.push(json!({ "toolResponse": { "functionResponses": results } }));
        }
        _ => {
            if !std::mem::replace(&mut said.open, true) {
                frames.push(json!({ "realtimeInput": { "activityStart": {} } }));
            }
            frames.extend(picture);
            let results: String = results
                .iter()
                .filter_map(|one| one["response"]["result"].as_str())
                .map(|text| format!("(What the steps came to: {text})\n"))
                .collect();
            frames.push(json!({ "realtimeInput": { "text": format!("{results}{words}") } }));
            frames.push(json!({ "realtimeInput": { "activityEnd": {} } }));
            said.open = false;
        }
    }
    frames
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn read_items(event: &Value) -> Vec<Heard> {
    let at = event["output_index"].as_u64().unwrap_or(0);
    match event["type"].as_str().unwrap_or_default() {
        "response.output_text.delta"
        | "response.text.delta"
        | "response.output_audio_transcript.delta"
        | "response.audio_transcript.delta" => vec![Heard::Text(text_of(&event["delta"]))],
        "response.output_audio.delta" | "response.audio.delta" => {
            vec![Heard::Sound(text_of(&event["delta"]))]
        }
        "response.output_item.added" if event["item"]["type"] == "function_call" => {
            vec![Heard::CallBegins {
                at,
                id: text_of(&event["item"]["call_id"]),
                name: text_of(&event["item"]["name"]),
            }]
        }
        "response.function_call_arguments.delta" => vec![Heard::CallGoesOn {
            at,
            piece: text_of(&event["delta"]),
        }],
        "response.function_call_arguments.done" => vec![Heard::Call {
            at,
            id: text_of(&event["call_id"]),
            name: text_of(&event["name"]),
            arguments: text_of(&event["arguments"]),
        }],
        "conversation.item.input_audio_transcription.completed" => {
            vec![Heard::User(text_of(&event["transcript"]))]
        }
        "response.done" => {
            let response = &event["response"];
            let mut heard = Vec::new();
            let output = response["output"].as_array().into_iter().flatten();
            for (at, item) in output.enumerate() {
                if item["type"] == "function_call" && item["status"] != "incomplete" {
                    heard.push(Heard::Call {
                        at: at as u64,
                        id: text_of(&item["call_id"]),
                        name: text_of(&item["name"]),
                        arguments: text_of(&item["arguments"]),
                    });
                }
            }
            if response["usage"].is_object() {
                heard.push(Heard::Used(super::mind::tokens_of(&response["usage"])));
            }
            heard.push(match response["status"].as_str().unwrap_or("completed") {
                "cancelled" => Heard::Interrupted,
                "failed" => Heard::Failed(
                    response["status_details"]["error"]["message"]
                        .as_str()
                        .unwrap_or("The live model could not answer.")
                        .to_owned(),
                ),
                "incomplete" => Heard::Failed("The reply was cut off.".into()),
                _ => Heard::Done,
            });
            heard
        }
        "error" => {
            let error = &event["error"];
            if text_of(&error["event_id"]).starts_with(QUIET) {
                return Vec::new();
            }
            vec![Heard::Failed(
                error["message"]
                    .as_str()
                    .unwrap_or("The live model refused.")
                    .to_owned(),
            )]
        }
        _ => Vec::new(),
    }
}

fn read_parts(event: &Value) -> Vec<Heard> {
    let mut heard = Vec::new();
    let content = &event["serverContent"];
    if let Some(words) = content["inputTranscription"]["text"].as_str() {
        heard.push(Heard::User(words.to_owned()));
    }
    for part in content["modelTurn"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(sound) = part["inlineData"]["data"].as_str() {
            heard.push(Heard::Sound(sound.to_owned()));
        }
        // What it thinks is not what it says.
        if let Some(text) = part["text"].as_str().filter(|_| part["thought"] != true) {
            heard.push(Heard::Text(text.to_owned()));
        }
    }
    if let Some(words) = content["outputTranscription"]["text"].as_str() {
        heard.push(Heard::Text(words.to_owned()));
    }
    let usage = &event["usageMetadata"];
    if usage.is_object() {
        let count = |name: &str| usage[name].as_u64().unwrap_or(0);
        heard.push(Heard::Used(Used {
            read: count("promptTokenCount") + count("toolUsePromptTokenCount"),
            written: count("responseTokenCount") + count("thoughtsTokenCount"),
        }));
    }
    if let Some(calls) = event["toolCall"]["functionCalls"].as_array() {
        for (at, call) in calls.iter().enumerate() {
            heard.push(Heard::Call {
                at: at as u64,
                id: text_of(&call["id"]),
                name: text_of(&call["name"]),
                arguments: call["args"].to_string(),
            });
        }
        // It waits for the results now.
        heard.push(Heard::Done);
    }
    if content["interrupted"] == true {
        heard.push(Heard::Interrupted);
    } else if content["turnComplete"] == true {
        heard.push(Heard::Done);
    }
    heard
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: &str = "data:image/jpeg;base64,AAAA";

    fn look(text: &str) -> Piece {
        Piece::Say {
            text: text.into(),
            picture: Some(PICTURE.into()),
            look: true,
        }
    }

    fn kinds(frames: &[Value]) -> Vec<&str> {
        frames
            .iter()
            .map(|frame| match frame["type"].as_str() {
                Some(kind) => kind,
                None if !frame["toolResponse"].is_null() => "toolResponse",
                None => frame["realtimeInput"]
                    .as_object()
                    .and_then(|all| all.keys().next())
                    .map_or("?", String::as_str),
            })
            .collect()
    }

    #[test]
    fn the_address_is_beside_the_chat_endpoint_on_the_same_host() {
        let beside = |endpoint: &str| {
            Wire::beside(endpoint, "live model").map(|(wire, url)| (wire, url.to_string()))
        };
        assert_eq!(
            beside("https://gateway.example.com/v1/chat/completions"),
            Some((
                Wire::OpenAi,
                "https://gateway.example.com/v1/realtime?model=live+model".into()
            ))
        );
        assert_eq!(
            beside("https://qwen.example.com/compatible-mode/v1/chat/completions"),
            Some((
                Wire::Qwen,
                "https://qwen.example.com/api-ws/v1/realtime?model=live+model".into()
            ))
        );
        let (wire, url) =
            beside("https://google.example.com/v1beta/openai/chat/completions").unwrap();
        assert_eq!(wire, Wire::Gemini);
        assert!(url.starts_with("https://google.example.com/ws/google.ai.generativelanguage"));
        assert!(!url.contains('?'), "no key and no model in the address");
        assert_eq!(beside("https://example.com/other"), None);
    }

    #[test]
    fn the_setup_leaves_the_end_of_speech_to_the_bar() {
        let tools = super::super::mind::tools();
        let setup = |speaks| Setup {
            model: "m",
            instructions: "Be brief.",
            tools: &tools,
            speaks,
            transcriber: None,
        };
        let openai = Wire::OpenAi.setup(&setup(true));
        assert_eq!(openai["session"]["output_modalities"], json!(["audio"]));
        assert!(openai["session"]["audio"]["input"]["turn_detection"].is_null());
        assert_eq!(openai["session"]["tools"][0]["name"], "act");
        assert_eq!(openai["session"]["tools"][0]["type"], "function");
        let quiet = Wire::OpenAi.setup(&setup(false));
        assert_eq!(quiet["session"]["output_modalities"], json!(["text"]));
        let gemini = Wire::Gemini.setup(&setup(false))["setup"].clone();
        assert_eq!(gemini["model"], "models/m");
        let automatic = &gemini["realtimeInputConfig"]["automaticActivityDetection"];
        assert_eq!(automatic["disabled"], true);
        let declared = gemini["tools"][0]["functionDeclarations"]
            .as_array()
            .unwrap();
        assert_eq!(declared.len(), tools.len());
        let ignore = declared.iter().find(|f| f["name"] == "ignore_speech");
        assert!(ignore.unwrap()["parameters"].is_null());
    }

    #[test]
    fn sound_becomes_half_as_many_samples_more() {
        let pcm: Vec<u8> = [0i16, 300, 600, 900]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let samples: Vec<i16> = faster(&pcm)
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert_eq!(samples, [0, 200, 400, 600, 800, 900]);
        assert!(faster(&[]).is_empty());
    }

    #[test]
    fn a_new_look_replaces_the_one_before() {
        let mut said = Said {
            open: true,
            ..Said::default()
        };
        let first = Wire::OpenAi.turn(&mut said, &[Piece::Voice(None), look("one")]);
        assert_eq!(
            kinds(&first),
            [
                "input_audio_buffer.commit",
                "conversation.item.create",
                "response.create"
            ]
        );
        assert!(!said.open);
        assert_eq!(first[1]["item"]["content"][1]["image_url"], PICTURE);
        let result = Piece::Result {
            id: "c1".into(),
            name: "act".into(),
            text: "done".into(),
        };
        let second = Wire::OpenAi.turn(&mut said, &[result, look("two")]);
        assert_eq!(
            kinds(&second),
            [
                "conversation.item.create",
                "conversation.item.delete",
                "conversation.item.create",
                "response.create"
            ]
        );
        assert_eq!(second[1]["item_id"], first[1]["item"]["id"]);
    }

    #[test]
    fn a_picture_for_qwen_always_comes_with_sound() {
        let mut said = Said::default();
        let frames = Wire::Qwen.turn(&mut said, &[look("now")]);
        assert_eq!(
            kinds(&frames),
            [
                "conversation.item.create",
                "input_audio_buffer.append",
                "input_image_buffer.append",
                "input_audio_buffer.commit",
                "response.create"
            ]
        );
        let glance = |open: bool| {
            let mut said = Said {
                open,
                ..Said::default()
            };
            Wire::Qwen.glance(&mut said, "x", Some(PICTURE)).len()
        };
        assert_eq!((glance(false), glance(true)), (1, 2));
    }

    #[test]
    fn gemini_goes_on_from_the_results_and_is_spoken_to_within_an_activity() {
        let mut said = Said::default();
        let mut frames = Wire::Gemini.voice(&mut said, &[0; 4]);
        frames.extend(Wire::Gemini.voice(&mut said, &[0; 4]));
        frames.extend(Wire::Gemini.turn(&mut said, &[Piece::Voice(None), look("the screen")]));
        assert_eq!(
            kinds(&frames),
            [
                "activityStart",
                "audio",
                "audio",
                "video",
                "text",
                "activityEnd"
            ]
        );
        let result = Piece::Result {
            id: "c1".into(),
            name: "act".into(),
            text: "done".into(),
        };
        let next = Wire::Gemini.turn(&mut said, &[result.clone(), look("after")]);
        assert_eq!(kinds(&next), ["video", "toolResponse"]);
        let response = &next[1]["toolResponse"]["functionResponses"][0];
        assert_eq!(
            response["response"],
            json!({ "result": "done", "then": "after" })
        );
        // Interrupted, its calls are void: what they came to is told in words.
        assert_eq!(kinds(&Wire::Gemini.interrupt(&mut said)), ["activityStart"]);
        let steered = Wire::Gemini.turn(&mut said, &[result, look("again")]);
        assert_eq!(kinds(&steered), ["video", "text", "activityEnd"]);
    }

    #[test]
    fn both_shapes_of_an_answer_are_read() {
        let words = |event: Value| Wire::OpenAi.read(&event);
        assert_eq!(
            words(json!({ "type": "response.audio_transcript.delta", "delta": "a" })),
            words(json!({ "type": "response.output_audio_transcript.delta", "delta": "a" }))
        );
        let quiet =
            json!({ "type": "error", "error": { "message": "x", "event_id": "quiet-cancel" } });
        assert!(words(quiet).is_empty());
        let done = words(json!({ "type": "response.done", "response": {
            "status": "completed",
            "output": [{ "type": "function_call", "call_id": "c", "name": "act", "arguments": "{}" }],
            "usage": { "input_tokens": 10, "output_tokens": 2 } } }));
        assert_eq!(done.len(), 3);
        assert_eq!(done[2], Heard::Done);
        let gemini = Wire::Gemini.read(&json!({
            "serverContent": { "modelTurn": { "parts": [
                { "text": "hm", "thought": true },
                { "inlineData": { "mimeType": "audio/pcm;rate=24000", "data": "QUJD" } } ] },
                "outputTranscription": { "text": "Tamam" }, "turnComplete": true },
            "usageMetadata": { "promptTokenCount": 7, "responseTokenCount": 3 } }));
        assert_eq!(
            gemini,
            [
                Heard::Sound("QUJD".into()),
                Heard::Text("Tamam".into()),
                Heard::Used(Used {
                    read: 7,
                    written: 3
                }),
                Heard::Done,
            ]
        );
    }
}
