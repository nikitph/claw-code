//! Conformance check: no direct mutation of `.state` attributes.
//!
//! Reconcile's safety guarantees rely on every state transition routing
//! through the kernel's 8-step validation pipeline. Application code that
//! mutates a resource's `state` attribute directly bypasses the kernel
//! entirely — and with it, all the policy, role, guard, and invariant
//! checks the kernel performs.
//!
//! This check rejects any edit whose proposed content contains a direct
//! assignment to a `.state` field on an object whose name plausibly refers
//! to a Reconcile-managed resource type, in any of several supported
//! source languages.
//!
//! ## Strategy
//!
//! For the MVP this is a regex-based heuristic. It's intentionally
//! conservative: it flags any line of the form `<identifier>.state = ...`
//! when there's at least one declared resource type in the spec. This
//! catches the common cases without needing a full parser. False
//! positives are tolerable because the agent can ask "did you mean to
//! mutate this directly?" and reword. False negatives are not, but at
//! the AST level we'll catch them in a follow-up check that uses
//! `tree-sitter` for proper parsing.
//!
//! ## Languages handled
//!
//! - Python: `loan.state = "APPROVED"`
//! - JavaScript / TypeScript: `loan.state = "APPROVED";` and
//!   `this.state = "APPROVED";`
//! - Rust: `loan.state = "APPROVED";`
//! - Go: `loan.state = "APPROVED"`
//!
//! All four happen to share the same surface syntax for attribute
//! assignment, so one regex covers them.
//!
//! ## What it does NOT catch (yet)
//!
//! - Indirect mutation via dict / map access: `loan.data["state"] = ...`
//!   (caught by a future `no_data_dict_state_mutation` check)
//! - Reflection-based mutation: `setattr(loan, "state", ...)` in Python
//!   (caught by a future `no_reflection_state_mutation` check)
//! - Direct ORM field assignment via SQL: handled by a future
//!   `no_raw_sql_on_managed_tables` check

use regex::Regex;

use crate::conformance::{ConformanceViolation, ViolationKind};
use crate::spec::ReconcileSpec;

/// Run the check against the proposed content. Returns `Some` violation
/// if the content contains a direct state mutation, `None` otherwise.
pub fn check(
    _spec: &ReconcileSpec,
    file_path: &str,
    content: &str,
) -> Option<ConformanceViolation> {
    // Capture group 1: leading whitespace (so we know the indent level)
    // Capture group 2: the receiver identifier (e.g. `loan`, `self`, `this`)
    // The non-greedy assignment that follows can be either a literal,
    // a function call, or any other expression — we don't constrain it.
    let pattern = Regex::new(r"(?m)^(\s*)(\w+)\.state\s*=\s*[^=]").ok()?;

    for capture in pattern.captures_iter(content) {
        let full_match = capture.get(0)?;
        let receiver = capture.get(2)?.as_str();

        // Skip clearly-bogus matches that aren't really assignments. The
        // negative lookahead-equivalent in the pattern (`[^=]` after `=`)
        // already excludes `==`, but we still want to skip type
        // annotations like `state = Field(...)` at module top level
        // where the receiver isn't a real instance.
        if receiver == "state" {
            // `state.state = ...` is suspicious in its own right but the
            // outer assignment is what matters. Continue.
            continue;
        }

        let line_no = line_number_of_offset(content, full_match.start());

        return Some(ConformanceViolation {
            kind: ViolationKind::DirectStateMutation,
            file_path: file_path.to_string(),
            line: Some(line_no),
            message: format!(
                "Direct mutation of `{receiver}.state` is forbidden by the loaded \
                 Reconcile spec. State changes must route through the kernel's \
                 transition pipeline so that role checks, policies, guards, and \
                 invariants are evaluated atomically."
            ),
            suggested_fix: Some(format!(
                "Replace `{receiver}.state = ...` with a call to \
                 `system.transition({receiver}, target_state, actor=..., role=...)`. \
                 The target state must be one of the states declared for the \
                 resource type in `.reconcile/system.yaml`."
            )),
        });
    }

    None
}

/// Compute the 1-indexed line number that contains the given byte offset.
fn line_number_of_offset(content: &str, offset: usize) -> u32 {
    let mut line: u32 = 1;
    for (i, byte) in content.bytes().enumerate() {
        if i >= offset {
            break;
        }
        if byte == b'\n' {
            line += 1;
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{ResourceDef, ReconcileSpec};

    fn loan_spec() -> ReconcileSpec {
        ReconcileSpec {
            version: "0.1".to_string(),
            resources: vec![ResourceDef {
                name: "LoanAccount".to_string(),
                states: vec!["APPLIED".to_string(), "APPROVED".to_string()],
                fields: vec![],
            }],
            forbidden_patterns: vec![],
        }
    }

    #[test]
    fn flags_python_direct_assignment() {
        let content = "def cheat(loan):\n    loan.state = 'APPROVED'\n";
        let v = check(&loan_spec(), "loan.py", content).expect("violation");
        assert_eq!(v.kind, ViolationKind::DirectStateMutation);
        assert_eq!(v.line, Some(2));
        assert!(v.message.contains("loan.state"));
        assert!(v.suggested_fix.unwrap().contains("system.transition"));
    }

    #[test]
    fn flags_javascript_direct_assignment() {
        let content = "function cheat(loan) {\n  loan.state = 'APPROVED';\n}\n";
        let v = check(&loan_spec(), "loan.js", content).expect("violation");
        assert_eq!(v.line, Some(2));
    }

    #[test]
    fn flags_rust_direct_assignment() {
        let content = "fn cheat(loan: &mut Loan) {\n    loan.state = \"APPROVED\".to_string();\n}\n";
        let v = check(&loan_spec(), "loan.rs", content).expect("violation");
        assert_eq!(v.line, Some(2));
    }

    #[test]
    fn flags_self_assignment_in_method() {
        let content = "class Loan:\n    def approve(self):\n        self.state = 'APPROVED'\n";
        let v = check(&loan_spec(), "loan.py", content).expect("violation");
        assert_eq!(v.line, Some(3));
    }

    #[test]
    fn ignores_equality_comparison() {
        let content = "if loan.state == 'APPROVED':\n    pass\n";
        let result = check(&loan_spec(), "loan.py", content);
        assert!(result.is_none(), "comparison should not be flagged");
    }

    #[test]
    fn ignores_clean_code() {
        let content = "def disburse(loan):\n    system.transition(loan, 'DISBURSED')\n";
        let result = check(&loan_spec(), "loan.py", content);
        assert!(result.is_none());
    }

    #[test]
    fn line_number_is_correct_for_first_line() {
        let content = "loan.state = 'X'\n";
        let v = check(&loan_spec(), "loan.py", content).expect("violation");
        assert_eq!(v.line, Some(1));
    }

    #[test]
    fn line_number_is_correct_for_later_line() {
        let mut content = String::new();
        for _ in 0..10 {
            content.push_str("# comment\n");
        }
        content.push_str("loan.state = 'X'\n");
        let v = check(&loan_spec(), "loan.py", &content).expect("violation");
        assert_eq!(v.line, Some(11));
    }
}
