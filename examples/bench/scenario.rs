//! What each scenario opens, shows and does.

use std::time::Duration;

use crate::results::label;

/// What the terminals run.
#[derive(Debug, PartialEq)]
pub enum Play {
    Scene,
    /// Fake Claude Code sessions in every state, with their hooks.
    Claude,
    /// Modest steady output.
    Tick,
    /// Echoes keys.
    Raw,
    Flood,
    FirstFloods,
}

#[derive(Debug, PartialEq)]
pub enum View {
    Near,
    /// One terminal at full size.
    Close,
    Far,
    /// Nothing visible.
    Away,
    Moving,
}

#[derive(Debug, PartialEq)]
pub struct Plan {
    pub name: &'static str,
    pub play: Play,
    pub view: View,
    /// Closes a terminal and opens another at this interval.
    pub churn: Option<Duration>,
    /// Types keys and times their echo.
    pub types: bool,
    /// Drags 200 of 1000 objects.
    pub drags: bool,
    pub minimized: bool,
}

const IDLE: Plan = Plan {
    name: "idle",
    play: Play::Scene,
    view: View::Near,
    churn: None,
    types: false,
    drags: false,
    minimized: false,
};

const PLANS: &[Plan] = &[
    IDLE,
    Plan { name: "active", play: Play::Tick, ..IDLE },
    Plan { name: "flood", play: Play::FirstFloods, view: View::Close, ..IDLE },
    Plan { name: "floods", play: Play::Flood, ..IDLE },
    Plan { name: "hidden", play: Play::Flood, view: View::Away, ..IDLE },
    Plan { name: "overview", view: View::Far, ..IDLE },
    Plan { name: "camera", play: Play::Tick, view: View::Moving, ..IDLE },
    Plan { name: "latency", play: Play::Raw, view: View::Close, types: true, ..IDLE },
    Plan { name: "drag", play: Play::Tick, drags: true, ..IDLE },
    Plan { name: "churn", churn: Some(Duration::from_millis(500)), ..IDLE },
    Plan { name: "minimized", play: Play::Tick, minimized: true, ..IDLE },
    Plan { name: "claude", play: Play::Claude, ..IDLE },
];

/// The standard set: scenario, terminals, seconds measured.
pub const SET: &[(&str, usize, f32)] = &[
    ("idle", 0, 5.0),
    ("idle", 4, 5.0),
    ("idle", 10, 5.0),
    ("idle", 20, 5.0),
    ("claude", 15, 7.0),
    ("floods", 10, 7.0),
    ("camera", 10, 7.0),
    ("latency", 1, 7.0),
    ("minimized", 10, 4.0),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    pub plan: &'static Plan,
    pub terminals: usize,
    pub seconds: f32,
    /// Memory kept on purpose, to check the compare command.
    pub leak_mb: usize,
}

impl Scenario {
    pub fn new(name: &str, terminals: usize, seconds: f32) -> Result<Self, String> {
        let Some(plan) = PLANS.iter().find(|p| p.name == name) else {
            let names: Vec<_> = PLANS.iter().map(|p| p.name).collect();
            return Err(format!("unknown scenario {name}, use one of: {}", names.join(", ")));
        };
        if terminals == 0 && (plan.types || plan.churn.is_some()) {
            return Err(format!("{name} needs a terminal"));
        }
        if !(seconds > 0.0 && seconds.is_finite()) {
            return Err("the measurement needs more than 0 seconds".into());
        }
        Ok(Self { plan, terminals, seconds, leak_mb: 0 })
    }

    /// As budgets name it: "idle 10".
    pub fn label(&self) -> String {
        label(self.plan.name, self.terminals)
    }
}
