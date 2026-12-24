//! Pure gate-weakening rule (AT-G1). Implemented by PD-DA-DIFFSCOPE-01.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffScopeVerdict {
    Ordinary,
    /// The diff touches this protected path.
    GateWeakening {
        path: String,
    },
}

pub fn classify_diff(_paths: &[String], _protected: &[String]) -> DiffScopeVerdict {
    unimplemented!("PD-DA-DIFFSCOPE-01")
}
