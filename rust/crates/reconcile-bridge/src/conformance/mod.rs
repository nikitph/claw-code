//! Build-time conformance checks against a Reconcile spec.
//!
//! Each check is a small structural analysis over a single proposed file
//! change. Checks are deterministic, fast, and side-effect free. They take
//! the parsed spec, the file path, and the proposed content, and return
//! either [`ConformanceResult::Conformant`] or
//! [`ConformanceResult::Violation`] with a structured violation describing
//! exactly what was wrong.
//!
//! ## Adding a new check
//!
//! 1. Add a new `ViolationKind` variant
//! 2. Add a new submodule with a `check(spec, file_path, content) -> Option<ConformanceViolation>` function
//! 3. Register the check in [`check_edit`] under the appropriate forbidden
//!    pattern kind from the spec
//! 4. Add unit tests in the submodule
//!
//! Checks are independent. The first violation found short-circuits the
//! evaluation. If you want exhaustive reporting, call individual checks
//! directly instead of [`check_edit`].

mod no_direct_state_mutation;

pub use crate::spec::{DEFAULT_SPEC_FILENAME, RECONCILE_DIR};

use crate::spec::ReconcileSpec;

/// The categorical kind of a conformance violation. Used by callers to
/// branch on violation types programmatically and to render structured
/// error messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViolationKind {
    /// Direct mutation of a `.state` attribute on a Reconcile-managed
    /// resource. Forbidden because state changes must route through the
    /// kernel's transition pipeline.
    DirectStateMutation,
}

impl ViolationKind {
    /// Short stable string identifier for the violation kind. Suitable for
    /// log messages, metrics, and JSON serialization.
    pub fn code(&self) -> &'static str {
        match self {
            Self::DirectStateMutation => "RB001_DIRECT_STATE_MUTATION",
        }
    }
}

/// A structured conformance violation. Carries enough information for the
/// runtime to construct a tool error that lets the agent self-correct.
#[derive(Debug, Clone)]
pub struct ConformanceViolation {
    /// What kind of violation this is.
    pub kind: ViolationKind,
    /// The file the violation was found in. Always populated; the path is
    /// passed in by the caller (the runtime knows what it's writing to).
    pub file_path: String,
    /// 1-indexed line number where the violation was detected, if known.
    pub line: Option<u32>,
    /// Human-readable explanation of why the change was rejected. Surfaced
    /// to the agent as a tool error so it can self-correct.
    pub message: String,
    /// Optional concrete suggestion for how to satisfy the spec instead.
    /// Strongly recommended — the agent uses this as the primary guidance
    /// for its next attempt.
    pub suggested_fix: Option<String>,
}

/// The outcome of running a conformance check on a proposed edit.
#[derive(Debug, Clone)]
pub enum ConformanceResult {
    /// The proposed content satisfies every check that applies under the
    /// loaded spec. The runtime should proceed to write the file.
    Conformant,
    /// At least one check found a violation. The runtime should reject the
    /// edit and surface the violation back to the agent.
    Violation(ConformanceViolation),
}

impl ConformanceResult {
    /// True if the result is conformant. Convenience for `if` callers that
    /// don't need to inspect the violation.
    pub fn is_conformant(&self) -> bool {
        matches!(self, Self::Conformant)
    }
}

/// Run all conformance checks that apply to the given spec against a
/// proposed file change. Returns the first violation found, or
/// [`ConformanceResult::Conformant`] if no check fires.
///
/// Currently runs:
///
/// - `no_direct_state_mutation` if `direct_state_mutation` appears in the
///   spec's `forbidden_patterns`
///
/// More checks will be added as the bridge grows. Each new check is
/// gated by its own forbidden-pattern entry in the spec, so projects can
/// adopt the checks they care about incrementally without inheriting
/// every rule the bridge knows about.
pub fn check_edit(spec: &ReconcileSpec, file_path: &str, content: &str) -> ConformanceResult {
    if spec.has_forbidden("direct_state_mutation") {
        if let Some(violation) = no_direct_state_mutation::check(spec, file_path, content) {
            return ConformanceResult::Violation(violation);
        }
    }
    ConformanceResult::Conformant
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{ForbiddenPattern, ReconcileSpec, ResourceDef};

    fn spec_with(patterns: Vec<ForbiddenPattern>) -> ReconcileSpec {
        ReconcileSpec {
            version: "0.1".to_string(),
            resources: vec![ResourceDef {
                name: "LoanAccount".to_string(),
                states: vec!["APPLIED".to_string(), "APPROVED".to_string()],
                fields: vec![],
            }],
            forbidden_patterns: patterns,
        }
    }

    #[test]
    fn conformant_when_no_patterns_declared() {
        let spec = spec_with(vec![]);
        // Even content that would violate the rule is conformant if the
        // pattern isn't enabled in the spec.
        let result = check_edit(&spec, "x.py", r#"loan.state = "APPROVED""#);
        assert!(result.is_conformant());
    }

    #[test]
    fn conformant_when_content_is_clean() {
        let spec = spec_with(vec![ForbiddenPattern {
            kind: "direct_state_mutation".to_string(),
            description: "no direct state mutation".to_string(),
        }]);
        let content = "def disburse(loan):\n    system.transition(loan, 'DISBURSED')\n";
        let result = check_edit(&spec, "x.py", content);
        assert!(result.is_conformant());
    }

    #[test]
    fn violation_when_direct_state_mutation_present() {
        let spec = spec_with(vec![ForbiddenPattern {
            kind: "direct_state_mutation".to_string(),
            description: "no direct state mutation".to_string(),
        }]);
        let content = "def cheat(loan):\n    loan.state = 'APPROVED'\n";
        let result = check_edit(&spec, "x.py", content);
        match result {
            ConformanceResult::Violation(v) => {
                assert_eq!(v.kind, ViolationKind::DirectStateMutation);
                assert_eq!(v.file_path, "x.py");
                assert_eq!(v.line, Some(2));
                assert!(v.suggested_fix.is_some());
            }
            ConformanceResult::Conformant => panic!("expected violation"),
        }
    }

    #[test]
    fn violation_kind_codes_are_stable() {
        assert_eq!(
            ViolationKind::DirectStateMutation.code(),
            "RB001_DIRECT_STATE_MUTATION"
        );
    }
}
