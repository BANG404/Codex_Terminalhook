//! Versioned, declarative task policy accepted by the background-task MCP tool.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryPreference {
    /// Select the shared daemon when configured, otherwise use the official queue.
    #[default]
    Auto,
    /// Require the existing shared Codex App Server daemon.
    Daemon,
    /// Require the official Codex queue compatibility path.
    Queue,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContinuationPolicy {
    /// The agent may continue unrelated work after submission.
    #[default]
    MayContinue,
    /// The agent should end the current turn when no useful independent work remains.
    EndTurn,
}

#[derive(Clone, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowSpec {
    /// DSL schema version. The current version is 1.
    #[serde(default = "current_version")]
    pub version: u8,
    /// Delivery transport policy. Auto preserves the installation's existing behavior.
    #[serde(default)]
    pub delivery: DeliveryPreference,
    /// Turn behavior hint. It never changes worker lifetime or result delivery.
    #[serde(default)]
    pub continuation: ContinuationPolicy,
}

impl Default for WorkflowSpec {
    fn default() -> Self {
        Self {
            version: current_version(),
            delivery: DeliveryPreference::default(),
            continuation: ContinuationPolicy::default(),
        }
    }
}

pub const fn current_version() -> u8 {
    1
}

impl WorkflowSpec {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != current_version() {
            return Err(format!(
                "workflow.version must be {}; received {}",
                current_version(),
                self.version
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_compatible_with_existing_submit_requests() {
        let workflow = WorkflowSpec::default();
        assert_eq!(workflow.version, 1);
        assert_eq!(workflow.delivery, DeliveryPreference::Auto);
        assert_eq!(workflow.continuation, ContinuationPolicy::MayContinue);
        assert!(workflow.validate().is_ok());
    }

    #[test]
    fn unsupported_versions_are_rejected() {
        let workflow = WorkflowSpec {
            version: 2,
            ..WorkflowSpec::default()
        };
        assert!(workflow.validate().is_err());
    }
}
