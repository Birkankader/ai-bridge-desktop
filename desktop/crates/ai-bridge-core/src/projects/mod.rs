//! Projects: the list derived from Claude's transcripts, and what the user decided about them.

pub mod commands;
pub mod deletion;
pub mod list;
pub mod store;
pub mod working_dir;

pub use commands::{FoundCommand, ProjectCommand};
pub use deletion::{AgentChats, ProjectDeletion};
pub use list::{
    get_projects_list, merge_projects, normalize_project_path, project_sessions_path, ProjectEntry,
};
pub use store::{ProjectMetaEntry, ProjectsStore};
pub use working_dir::{is_same_working_dir, working_dir_name};
