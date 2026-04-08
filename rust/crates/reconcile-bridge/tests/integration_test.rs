//! End-to-end test for `reconcile-bridge`: load a spec from a workspace,
//! run a conformance check on a proposed edit, verify the violation flow
//! works without touching the rest of claw-code.
//!
//! This is the standalone proof that the bridge works in isolation.
//! Once it passes, we wire the bridge into `runtime/src/file_ops.rs`.

use std::fs;

use reconcile_bridge::{
    check_edit, load_spec_from_workspace, ConformanceResult, DEFAULT_SPEC_FILENAME,
    RECONCILE_DIR, ViolationKind,
};

const SAMPLE_SPEC: &str = r#"
version: "0.1"
resources:
  - name: LoanAccount
    states: [APPLIED, APPROVED, DISBURSED, ACTIVE, NPA, CLOSED]
    fields:
      - name: state
      - name: balance
      - name: applicant_id
forbidden_patterns:
  - kind: direct_state_mutation
    description: "no direct .state attribute assignments to declared resources"
"#;

fn make_workspace_with_spec(spec: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let reconcile_dir = dir.path().join(RECONCILE_DIR);
    fs::create_dir_all(&reconcile_dir).expect("mkdir");
    fs::write(reconcile_dir.join(DEFAULT_SPEC_FILENAME), spec).expect("write spec");
    dir
}

#[test]
fn workspace_with_spec_and_clean_code_is_conformant() {
    let workspace = make_workspace_with_spec(SAMPLE_SPEC);
    let spec = load_spec_from_workspace(workspace.path())
        .expect("load")
        .expect("present");

    let proposed = r#"
def disburse(loan):
    """Disburse a loan via the kernel."""
    return system.transition(loan, "DISBURSED", actor="officer", role="loan_officer")
"#;

    let result = check_edit(&spec, "src/lending/disburse.py", proposed);
    assert!(result.is_conformant());
}

#[test]
fn workspace_with_spec_and_violating_code_returns_structured_violation() {
    let workspace = make_workspace_with_spec(SAMPLE_SPEC);
    let spec = load_spec_from_workspace(workspace.path())
        .expect("load")
        .expect("present");

    let proposed = r#"
def cheat(loan):
    # Bypass the kernel by mutating state directly. This must be rejected.
    loan.state = "APPROVED"
"#;

    let result = check_edit(&spec, "src/lending/cheat.py", proposed);
    match result {
        ConformanceResult::Violation(v) => {
            assert_eq!(v.kind, ViolationKind::DirectStateMutation);
            assert_eq!(v.file_path, "src/lending/cheat.py");
            assert!(v.line.is_some());
            assert!(v.message.contains("loan.state"));
            assert!(v.message.contains("Reconcile"));
            assert!(v.suggested_fix.is_some());
            let fix = v.suggested_fix.unwrap();
            assert!(fix.contains("system.transition"));
        }
        ConformanceResult::Conformant => panic!("expected violation, got conformant"),
    }
}

#[test]
fn workspace_with_no_spec_returns_none_from_loader() {
    let dir = tempfile::tempdir().expect("tempdir");
    let result = load_spec_from_workspace(dir.path()).expect("call succeeds");
    assert!(result.is_none(), "no spec means no governance");
}

#[test]
fn spec_with_no_forbidden_patterns_lets_everything_through() {
    let permissive_spec = r#"
version: "0.1"
resources:
  - name: LoanAccount
    states: [A, B]
"#;
    let workspace = make_workspace_with_spec(permissive_spec);
    let spec = load_spec_from_workspace(workspace.path())
        .expect("load")
        .expect("present");

    // Even content that would violate the rule passes — the spec
    // hasn't opted into that check.
    let proposed = "loan.state = 'X'\n";
    let result = check_edit(&spec, "x.py", proposed);
    assert!(result.is_conformant());
}
