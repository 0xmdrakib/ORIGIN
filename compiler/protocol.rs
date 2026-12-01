//! Wire revisions are explicit compatibility boundaries, separate from the
//! package version. Clients must check these before interpreting derived data.
pub const SYNTAX_SCHEMA: &str = "origin.syntax/0.16";
pub const SEMANTIC_SCHEMA: &str = "origin.semantic/0.18";
pub const INSPECTION_SCHEMA: &str = "origin.inspection/0.19";
pub const DIAGNOSTICS_SCHEMA: &str = "origin.diagnostics/0.17";
pub const EXECUTION_SCHEMA: &str = "origin.execution/0.17";
pub const RENAME_SCHEMA: &str = "origin.rename/0.18";
pub const RENAME_PREVIEW_SCHEMA: &str = "origin.rename-preview/0.18";
pub const PROJECT_SCHEMA: &str = "origin.project/0.16";
pub const PROJECT_MANIFEST_SCHEMA: &str = "origin.project-manifest/0.1";
pub const PROJECT_SEMANTIC_SCHEMA: &str = "origin.project-semantic/0.15";
pub const PROJECT_RENAME_SCHEMA: &str = "origin.project-rename/0.15";
pub const PROJECT_RENAME_PREVIEW_SCHEMA: &str = "origin.project-rename-preview/0.15";
pub const RECOVERY_SCHEMA: &str = "origin.syntax-recovery/0.12";
pub const FORMAT_SCHEMA: &str = "origin.format/0.4";
pub const EFFECTS_SCHEMA: &str = "origin.effects/0.8";
pub const IR_SCHEMA: &str = "origin.ir/0.2";
pub const NATIVE_SCHEMA: &str = "origin.native/0.2";
pub const TESTS_SCHEMA: &str = "origin.tests/0.2";
pub const APPLY_SCHEMA: &str = "origin.project-apply/0.1";
pub const APPLY_RESULT_SCHEMA: &str = "origin.project-apply-result/0.1";
pub const JOURNAL_SCHEMA: &str = "origin.edit-journal/0.1";
pub const EDIT_INSPECTION_SCHEMA: &str = "origin.edit-inspection/0.1";
pub const RECOVERY_EDIT_SCHEMA: &str = "origin.edit-recovery/0.1";
pub const RECOVERY_RESULT_SCHEMA: &str = "origin.edit-recovery-result/0.1";
