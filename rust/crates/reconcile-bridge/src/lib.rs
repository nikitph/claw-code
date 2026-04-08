//! `reconcile-bridge` — in-process integration between claw-code's runtime and
//! a Reconcile system definition.
//!
//! The bridge loads a `reconcile.system.yaml` from a workspace root, parses it
//! into a typed [`ReconcileSpec`], and runs structural conformance checks
//! against proposed code edits before they are applied to disk. Violations are
//! returned as typed [`ConformanceViolation`] values that downstream tool
//! handlers in claw-code's `runtime` crate can convert into tool errors and
//! surface back to the agent.
//!
//! ## What this crate is *not*
//!
//! - It is **not** the Reconcile runtime kernel. The kernel
//!   (`reconcile-core` in the sibling `reconcile` workspace) enforces state
//!   transitions for live institutional software. This crate is the
//!   **build-time** half: it ensures generated code is structurally
//!   conformant *before* the runtime is ever invoked.
//! - It does **not** spawn external processes. Every check runs in-process,
//!   in microseconds, with structured violation results.
//!
//! ## Minimal usage
//!
//! ```no_run
//! use reconcile_bridge::{load_spec_from_workspace, check_edit, ConformanceResult};
//! use std::path::Path;
//!
//! let workspace = Path::new("/path/to/project");
//! let spec = load_spec_from_workspace(workspace)
//!     .expect("workspace has a reconcile spec")
//!     .expect("spec parsed cleanly");
//!
//! let proposed = "loan.state = \"APPROVED\"  # this should be rejected\n";
//! match check_edit(&spec, "src/lending/loan.py", proposed) {
//!     ConformanceResult::Conformant => println!("ok to write"),
//!     ConformanceResult::Violation(v) => println!("violation: {}", v.message),
//! }
//! ```

pub mod conformance;
pub mod error;
pub mod spec;

pub use conformance::{
    check_edit, ConformanceResult, ConformanceViolation, ViolationKind,
    DEFAULT_SPEC_FILENAME, RECONCILE_DIR,
};
pub use error::{Error, Result};
pub use spec::{
    load_spec_from_path, load_spec_from_workspace, FieldDef, ForbiddenPattern, ReconcileSpec,
    ResourceDef,
};
