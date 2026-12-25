//! Voice control: the user talks and the app does it on their computer, with their mouse and
//! keyboard.
//!
//! * [`grammar`] understands the everyday commands (Turkish and English) with no model asked.
//! * [`mind`] is the model for everything else; its steps run while it is still writing them
//!   ([`steps`]).
//! * [`live`] is a model that hears the user and sees the screen itself, and answers aloud; [`wire`]
//!   holds the protocols it speaks.
//! * [`hands`] is the helper program that sees and moves the desktop.
//! * [`policy`] decides what needs the user's yes.
//! * [`session`] ties them together while voice control is open; [`service`] opens and closes it.
//! * [`speech`] turns speech into words on this computer when no provider does; [`turkish`] is its model
//!   for Turkish.
//! * [`lexicon`] knows how the English words of people who make software sound in Turkish, and writes
//!   them as they are spelled.
//! * [`store`] keeps the user's choices, memories and routines.

pub mod grammar;
pub mod hands;
mod lexicon;
pub mod live;
pub mod mind;
pub mod policy;
mod programs;
pub mod service;
pub mod session;
#[cfg(test)]
mod session_tests;
pub mod speech;
pub mod steps;
pub mod store;
mod turkish;
mod wire;

pub use service::VoiceControl;

/// The title of the voice control bar's window. The helper leaves the bar out by it: a click or a
/// word on the bar is an answer to the agent, not the user taking the computer.
pub const BAR_TITLE: &str = "AI Bridge Voice Control";

/// The title of the window that shows a longer answer. The helper never lists it, and what it clicks
/// goes through it to the program below.
pub const CARD_TITLE: &str = "AI Bridge Voice Card";

/// Whether a window is one of voice control's own.
pub fn is_own_window(title: &str) -> bool {
    [BAR_TITLE, CARD_TITLE].contains(&title.trim())
}

/// What the helper says when no installed app has the name.
pub const NO_SUCH_APP: &str = "No installed app has that name.";

/// The shapes that can be drawn over the screen.
pub const MARK_SHAPES: [&str; 7] = ["point", "box", "circle", "arrow", "line", "label", "number"];

/// The schema of one drawing, for the model.
pub fn mark_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "shape": { "type": "string", "enum": MARK_SHAPES, "description": "circle and box: around an element or area; point: a ring on one place; arrow and line: from x, y to to_x, to_y; label: words alone; number: a numbered badge" },
            "element": { "type": "integer" },
            "x": { "type": "number" }, "y": { "type": "number" },
            "width": { "type": "number" }, "height": { "type": "number" },
            "to_x": { "type": "number" }, "to_y": { "type": "number" },
            "number": { "type": "integer" },
            "text": { "type": "string", "description": "A few words beside it, in the user's language" },
            "seconds": { "type": "number", "description": "How long it stays; 0 keeps it (default 6)" },
        },
        "required": ["shape"],
    })
}

/// A new file for a screen recording, in the user's Videos folder.
pub fn recording_file() -> Result<std::path::PathBuf, String> {
    let folder = dirs::video_dir()
        .or_else(dirs::home_dir)
        .ok_or("This computer has no Videos folder.")?
        .join("AI Bridge");
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("{} could not be made: {error}", folder.display()))?;
    let stamp = jiff::Zoned::now().strftime("%Y-%m-%d-%H-%M-%S");
    Ok(folder.join(format!("screen-{stamp}.mp4")))
}
