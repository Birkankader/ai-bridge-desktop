//! Targeted actions on controls observed together in the foreground window.
use super::driver::{Driver, DriverResult};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::time::Instant;

const MAX_STEPS: usize = 8;
const MAX_VALUE: usize = 5000;

#[derive(Clone)]
pub struct Window {
    #[cfg(windows)]
    pub(crate) test: Option<std::sync::Arc<super::app_test::AppTest>>,
    pub handle: usize,
    pub pid: u32,
    pub title: String,
}

#[derive(Clone)]
pub struct Target {
    pub runtime_id: Vec<i32>,
    pub name: String,
    pub automation_id: String,
    pub role: i32,
    pub kind: String,
    pub enabled: bool,
}

pub struct Snapshot {
    pub window: Window,
    pub targets: Vec<Target>,
    pub partial: bool,
}

impl Snapshot {
    pub(super) fn describe(&self, id: &str) -> String {
        let controls = self.targets.iter().enumerate().map(|(i,t)|
            json!({"target":i+1,"role":t.kind,"name":t.name.chars().take(200).collect::<String>(),
                "automationId":t.automation_id.chars().take(200).collect::<String>(),"enabled":t.enabled})
        ).collect::<Vec<_>>();
        json!({"snapshot":id,"window":self.window.title,"controls":controls,"partial":self.partial})
            .to_string()
    }
}

#[derive(Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Invoke { target: usize },
    SetValue { target: usize, value: String },
    VerifyValue { target: usize, value: String },
    WaitEnabled { target: usize },
}

impl Action {
    fn target(&self) -> usize {
        match self {
            Self::Invoke { target }
            | Self::WaitEnabled { target }
            | Self::SetValue { target, .. }
            | Self::VerifyValue { target, .. } => *target,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sequence {
    pub snapshot: String,
    steps: Vec<Action>,
}

impl Sequence {
    pub fn parse(args: &Map<String, Value>) -> DriverResult<Self> {
        let sequence: Self =
            serde_json::from_value(Value::Object(args.clone())).map_err(|e| e.to_string())?;
        if !(1..=MAX_STEPS).contains(&sequence.steps.len()) {
            return Err(format!("Provide 1 to {MAX_STEPS} steps."));
        }
        for step in &sequence.steps {
            if let Action::SetValue { value, .. } | Action::VerifyValue { value, .. } = step {
                if value.chars().count() > MAX_VALUE || value.contains(char::from(0)) {
                    return Err(format!(
                        "Values must have at most {MAX_VALUE} characters and contain no NUL."
                    ));
                }
            }
        }
        Ok(sequence)
    }

    pub async fn run(&self, driver: &dyn Driver, snapshot: &Snapshot) -> DriverResult<String> {
        for step in &self.steps {
            let target = step.target();
            if !(1..=snapshot.targets.len()).contains(&target) {
                return Err(format!("Unknown target {target}. No steps ran."));
            }
        }
        let mut times = Vec::new();
        for (index, action) in self.steps.iter().enumerate() {
            let target = action.target();
            let started = Instant::now();
            let result = driver
                .control_step(&snapshot.window, &snapshot.targets[target - 1], action)
                .await;
            times.push(started.elapsed().as_millis());
            if let Err(error) = result {
                return Err(format!("Stopped at step {} (target {}): {}. {} earlier steps completed. Inspect the window before retrying. Step durations (ms): {times:?}",index+1,target,error,index));
            }
        }
        Ok(json!({"completed":times.len(),"stepMs":times}).to_string())
    }
}

pub(super) fn tools() -> [Value; 2] {
    let target = json!({"type":"integer","minimum":1});
    let step = |verb: &str, value: bool| {
        let mut schema = json!({"type":"object","properties":{"action":{"type":"string","enum":[verb]},"target":target},"required":["action","target"],"additionalProperties":false});
        if value {
            schema["properties"]["value"] = json!({"type":"string","maxLength":MAX_VALUE});
            schema["required"] = json!(["action", "target", "value"]);
        }
        schema
    };
    [
        json!({"name":"list_controls","description":"List controls of the Windows app under test, or the foreground window outside an app test. Returns a snapshot ID and numeric targets for run_control_sequence. During a test the optional window is an exact title on the test desktop.","inputSchema":{"type":"object","properties":{"window":{"type":"string","description":"Exact title during an app test. Omit to use the top test window."}},"additionalProperties":false}}),
        json!({"name":"run_control_sequence","description":"Run 1 to 8 ordered steps on targets from the latest list_controls snapshot. invoke activates a button, set_value replaces a field, verify_value checks exact text, wait_enabled waits briefly for a listed control. Stops on the first failed check or action. Earlier steps are not undone.","inputSchema":{"type":"object","properties":{"snapshot":{"type":"string"},"steps":{"type":"array","minItems":1,"maxItems":MAX_STEPS,"items":{"oneOf":[step("invoke",false),step("set_value",true),step("verify_value",true),step("wait_enabled",false)]}}},"required":["snapshot","steps"],"additionalProperties":false}}),
    ]
}
