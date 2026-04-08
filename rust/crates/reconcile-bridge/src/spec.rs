//! Spec types and YAML loader.
//!
//! The MVP spec format is intentionally minimal — just enough to drive the
//! first conformance check. Once the integration is proven end-to-end this
//! representation will be replaced by `reconcile_core::ReconcileSystem`,
//! which carries the full 9-tuple model with state machines, policies,
//! invariants, controllers, and graph relationships. Until then we use this
//! local representation so the bridge has zero coupling to the upstream
//! kernel and can be developed and tested in isolation.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// The directory inside a workspace where the reconcile spec lives.
pub const RECONCILE_DIR: &str = ".reconcile";

/// The canonical filename for a workspace's reconcile spec.
pub const DEFAULT_SPEC_FILENAME: &str = "system.yaml";

/// A parsed reconcile spec for a single workspace.
///
/// This is the *minimal* representation used by the MVP. Real Reconcile
/// systems carry many more components (events, transitions, policies,
/// invariants, controllers, graph relationships). The bridge will grow into
/// the full model as more conformance checks are added.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReconcileSpec {
    /// Schema version of the spec format itself (not the project version).
    /// Used so the bridge can refuse to parse specs from a newer version
    /// than it understands.
    pub version: String,

    /// Declared resource types in this workspace.
    pub resources: Vec<ResourceDef>,

    /// Declared structural patterns that must not appear in generated code.
    /// Each pattern names a check kind that the bridge knows how to run.
    #[serde(default)]
    pub forbidden_patterns: Vec<ForbiddenPattern>,
}

impl ReconcileSpec {
    /// Schema versions of the spec format that this bridge can parse.
    pub const SUPPORTED_VERSIONS: &'static [&'static str] = &["0.1"];

    /// Look up a resource by its declared name.
    pub fn resource(&self, name: &str) -> Option<&ResourceDef> {
        self.resources.iter().find(|r| r.name == name)
    }

    /// All declared resource names. Used by conformance checks to determine
    /// whether an identifier in source code refers to a known resource type.
    pub fn resource_names(&self) -> Vec<&str> {
        self.resources.iter().map(|r| r.name.as_str()).collect()
    }

    /// True if any forbidden pattern with the given kind is declared.
    pub fn has_forbidden(&self, kind: &str) -> bool {
        self.forbidden_patterns.iter().any(|p| p.kind == kind)
    }

    /// Validate the spec against the bridge's structural rules. Returns the
    /// first violation found, or `None` if the spec is well-formed.
    fn validate(&self) -> std::result::Result<(), String> {
        if !Self::SUPPORTED_VERSIONS.contains(&self.version.as_str()) {
            return Err(format!(
                "unsupported spec version '{}' (supported: {})",
                self.version,
                Self::SUPPORTED_VERSIONS.join(", ")
            ));
        }
        if self.resources.is_empty() {
            return Err("spec declares no resources".to_string());
        }
        for resource in &self.resources {
            if resource.name.is_empty() {
                return Err("resource has empty name".to_string());
            }
            if resource.states.is_empty() {
                return Err(format!(
                    "resource '{}' declares no states",
                    resource.name
                ));
            }
        }
        Ok(())
    }
}

/// A declared resource type.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResourceDef {
    /// The resource's type name as it appears in source code (e.g.
    /// `LoanAccount`). Used by conformance checks to identify whether an
    /// identifier in proposed code refers to a known resource.
    pub name: String,

    /// All lifecycle states this resource can occupy. Used by checks that
    /// need to know whether a string literal in source code corresponds to
    /// a declared state.
    pub states: Vec<String>,

    /// Declared fields on the resource. Used by checks that need to know
    /// whether an attribute access on a resource refers to a managed field.
    #[serde(default)]
    pub fields: Vec<FieldDef>,
}

/// A declared field on a resource type.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FieldDef {
    pub name: String,
    /// Optional declared type for the field (e.g. "string", "money", "uuid").
    /// Not used by the MVP conformance checks but reserved for future use.
    #[serde(default)]
    pub kind: Option<String>,
}

/// A structural pattern that the bridge must reject in generated code.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForbiddenPattern {
    /// The check kind. Must match a check that the bridge knows how to run.
    /// See [`crate::conformance`] for the registered kinds.
    pub kind: String,
    /// Human-readable description of why the pattern is forbidden. Surfaced
    /// in violation messages.
    pub description: String,
}

/// Load a spec from an explicit file path. Returns the parsed spec or an
/// error explaining why parsing failed.
///
/// Most callers should prefer [`load_spec_from_workspace`] which knows where
/// to look in a workspace.
pub fn load_spec_from_path(path: &Path) -> Result<ReconcileSpec> {
    let raw = fs::read_to_string(path).map_err(|source| Error::SpecReadFailed {
        path: path.to_path_buf(),
        source,
    })?;
    let spec: ReconcileSpec =
        serde_yaml::from_str(&raw).map_err(|source| Error::SpecParseFailed {
            path: path.to_path_buf(),
            source,
        })?;
    spec.validate().map_err(|reason| Error::SpecInvalid {
        path: path.to_path_buf(),
        reason,
    })?;
    Ok(spec)
}

/// Look for a reconcile spec at the canonical location inside a workspace
/// (`<workspace>/.reconcile/system.yaml`). Returns:
///
/// - `Ok(Some(spec))` — a spec was found and loaded successfully
/// - `Ok(None)` — no spec exists at the canonical location (the workspace
///   is not Reconcile-governed; the runtime should proceed without
///   conformance checks)
/// - `Err(_)` — a spec exists but failed to load or parse
pub fn load_spec_from_workspace(workspace_root: &Path) -> Result<Option<ReconcileSpec>> {
    let spec_path: PathBuf = workspace_root.join(RECONCILE_DIR).join(DEFAULT_SPEC_FILENAME);
    if !spec_path.exists() {
        return Ok(None);
    }
    Ok(Some(load_spec_from_path(&spec_path)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_spec_yaml() -> &'static str {
        r#"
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
"#
    }

    #[test]
    fn parses_minimal_spec() {
        let spec: ReconcileSpec =
            serde_yaml::from_str(sample_spec_yaml()).expect("spec parses");
        assert_eq!(spec.version, "0.1");
        assert_eq!(spec.resources.len(), 1);
        assert_eq!(spec.resources[0].name, "LoanAccount");
        assert_eq!(spec.resources[0].states.len(), 6);
        assert!(spec.has_forbidden("direct_state_mutation"));
    }

    #[test]
    fn validates_unsupported_version() {
        let yaml = r#"
version: "999.0"
resources:
  - name: X
    states: [A]
"#;
        let spec: ReconcileSpec = serde_yaml::from_str(yaml).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(err.contains("unsupported spec version"));
    }

    #[test]
    fn validates_empty_resources() {
        let yaml = r#"
version: "0.1"
resources: []
"#;
        let spec: ReconcileSpec = serde_yaml::from_str(yaml).unwrap();
        assert!(spec.validate().unwrap_err().contains("no resources"));
    }

    #[test]
    fn validates_resource_with_no_states() {
        let yaml = r#"
version: "0.1"
resources:
  - name: Empty
    states: []
"#;
        let spec: ReconcileSpec = serde_yaml::from_str(yaml).unwrap();
        assert!(spec
            .validate()
            .unwrap_err()
            .contains("declares no states"));
    }

    #[test]
    fn loads_from_workspace_when_present() {
        let dir = tempfile::tempdir().unwrap();
        let reconcile_dir = dir.path().join(RECONCILE_DIR);
        std::fs::create_dir_all(&reconcile_dir).unwrap();
        std::fs::write(reconcile_dir.join(DEFAULT_SPEC_FILENAME), sample_spec_yaml()).unwrap();

        let loaded = load_spec_from_workspace(dir.path()).unwrap();
        assert!(loaded.is_some());
        assert_eq!(loaded.unwrap().resources[0].name, "LoanAccount");
    }

    #[test]
    fn returns_none_when_no_spec_in_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load_spec_from_workspace(dir.path()).unwrap();
        assert!(loaded.is_none());
    }

    #[test]
    fn returns_error_when_spec_is_malformed() {
        let dir = tempfile::tempdir().unwrap();
        let reconcile_dir = dir.path().join(RECONCILE_DIR);
        std::fs::create_dir_all(&reconcile_dir).unwrap();
        std::fs::write(
            reconcile_dir.join(DEFAULT_SPEC_FILENAME),
            "this: is: not: valid: yaml: at: all\n  - hahaha",
        )
        .unwrap();

        let result = load_spec_from_workspace(dir.path());
        assert!(matches!(result, Err(Error::SpecParseFailed { .. })));
    }
}
