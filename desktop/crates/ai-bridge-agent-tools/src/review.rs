//! `ai-bridge-agent-tools review`: the app's review of a pull request, on a change in a local Git
//! repository. It goes through the steps of the app's own reviews (`ai_bridge_core::handlers::
//! review_local`), so what the benchmark in `bench/review` measures is what the user gets. The app
//! never starts it, and nothing it finds is posted or kept among the app's reviews.

use crate::headless::HeadlessHost;
use ai_bridge_core::atlassian::reviews::Reviews;
use ai_bridge_core::credential_store::platform_store;
use ai_bridge_core::handlers::{review_local, LocalReview};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::{AppInfo, Envelope, Paths, Services};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

pub const USAGE: &str =
    "usage: ai-bridge-agent-tools review --cwd <checkout> --base <commit> --reviews <file>
                                    [--pull-request <file>] [--diff-only]

Reviews the change between a base commit and the checkout's HEAD as the app reviews a pull request,
with the built-in agent's provider settings, and prints one JSON object: the review as the app would
save it, the turns of the agent it took and what they used. Which step runs goes to stderr.

  --cwd <checkout>         a checkout of the change; the review writes its notes into it, so use one
                           that can be thrown away, and a fresh one for the next review
  --base <commit>          the commit or branch the change goes to
  --reviews <file>         where the review is saved. A review of a later commit with the same file is
                           told what the one before it found, as after a push to a pull request
  --pull-request <file>    JSON with the pull request's `title` and `description`
  --diff-only              the model reads the diff alone; no agent reads the checkout

Exit codes: 0 reviewed, 1 not reviewed, 2 a wrong command line.";

#[derive(Debug, Default, PartialEq)]
struct Options {
    cwd: PathBuf,
    base: String,
    reviews: PathBuf,
    pull_request: Option<PathBuf>,
    diff_only: bool,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(name) = args.next() {
        let mut value = || {
            args.next()
                .filter(|value| !value.trim().is_empty())
                .cloned()
                .ok_or_else(|| format!("{name} needs a value."))
        };
        match name.as_str() {
            "--cwd" => options.cwd = value()?.into(),
            "--base" => options.base = value()?,
            "--reviews" => options.reviews = value()?.into(),
            "--pull-request" => options.pull_request = Some(value()?.into()),
            "--diff-only" => options.diff_only = true,
            _ => return Err(format!("Unknown option: {name}")),
        }
    }
    if !options.cwd.is_absolute() || !options.reviews.is_absolute() {
        return Err("--cwd and --reviews are needed, as absolute paths.".to_owned());
    }
    if options.base.is_empty() {
        return Err("--base is needed.".to_owned());
    }
    Ok(options)
}

/// Nothing listens: the review's answer is its result.
struct Nobody;

impl Sink for Nobody {
    fn send_to(&self, _: &str, _: Envelope) -> Result<(), SinkError> {
        Ok(())
    }
    fn broadcast(&self, _: Envelope) -> Result<(), SinkError> {
        Ok(())
    }
}

async fn review(options: &Options) -> Result<Value, String> {
    let said = match &options.pull_request {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?
        }
        None => Value::Null,
    };
    let paths = Paths::from_env().ok_or("The home folder was not found.")?;
    let services = Services::new(
        paths,
        Arc::new(HeadlessHost::new(platform_store())),
        Arc::new(Nobody),
        AppInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            client_info: "AI Bridge review benchmark".into(),
        },
    );
    let reviews = Reviews::at(&options.reviews);
    let change = LocalReview {
        checkout: &options.cwd,
        base: &options.base,
        title: said["title"].as_str().unwrap_or(""),
        description: said["description"].as_str().unwrap_or(""),
        reviews: &reviews,
        diff_only: options.diff_only,
    };
    let outcome = review_local(&services, change, &|stage| {
        eprintln!("step: {}", stage.as_str());
    })
    .await;
    services.shutdown_all().await;
    outcome
}

/// The subcommand: the arguments after `review`.
pub async fn run(args: &[String]) -> i32 {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{USAGE}");
        return 0;
    }
    let options = match parse(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return 2;
        }
    };
    match review(&options).await {
        Ok(answer) => {
            println!("{answer}");
            0
        }
        Err(error) => {
            eprintln!("error: {error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn a_review_needs_a_checkout_a_base_and_a_file_for_its_reviews() {
        let root = std::env::temp_dir();
        let (cwd, file) = (root.join("change"), root.join("reviews.json"));
        let args = |rest: &[&str]| {
            let mut args = vec!["--cwd".to_owned(), cwd.to_string_lossy().into_owned()];
            args.extend(["--reviews".to_owned(), file.to_string_lossy().into_owned()]);
            args.extend(rest.iter().map(|each| (*each).to_owned()));
            args
        };
        let options = parse(&args(&["--base", "main", "--diff-only"])).unwrap();
        assert_eq!(options.base, "main");
        assert!(options.diff_only && options.pull_request.is_none());
        assert!(parse(&args(&[])).unwrap_err().contains("--base"));
        assert!(parse(&args(&["--base"])).unwrap_err().contains("value"));
        assert!(parse(&args(&["--base", "main", "--post"])).is_err());
        assert!(parse(&words("--cwd change --reviews r.json --base main")).is_err());
    }
}
