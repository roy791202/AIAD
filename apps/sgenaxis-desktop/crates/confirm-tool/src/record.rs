//! What the verifier keeps, outside of the repository (D-P3-31). The tool itself makes no
//! file. It says what was found and what would be written; it has written nothing.
use crate::asked::Asked;
use crate::rules::{Found, State};
use crate::text::is_commit;
use std::fmt;

pub struct Record {
    pub asked: Asked,
    pub time: String,
    pub built_of: String,
    pub found: Found,
}

impl Record {
    /// Whether every rule holds, for every gate.
    pub fn is_all_shown(&self) -> bool {
        let gates = &self.found.gates;
        let is_shown = |name| self.found.state_of(name) == State::Holds;
        !gates.is_empty() && gates.iter().all(|gate| is_shown(gate.name))
    }
}

impl fmt::Display for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Found {
            head,
            target,
            gates,
            items,
        } = &self.found;
        let built_of = Some(&*self.built_of).filter(|commit| is_commit(commit));
        writeln!(f, "check of a confirmation (nothing was written)")?;
        writeln!(f, "tool: {}", built_of.unwrap_or("of an unknown commit"))?;
        writeln!(f, "time: {}", self.time)?;
        writeln!(f, "repository: {}", self.asked.repository)?;
        writeln!(f, "pull request: {}", self.asked.number)?;
        writeln!(f, "head: {head}")?;
        writeln!(f, "target branch: {target}")?;
        for gate in gates {
            let runs = gate.runs.iter().map(|(id, n)| format!("{id} attempt {n}"));
            let runs: Vec<String> = runs.collect();
            let runs = Some(runs.join(", ")).filter(|runs| !runs.is_empty());
            let runs = runs.unwrap_or_else(|| "not known".to_owned());
            writeln!(f, "runs of {}: {runs}", gate.name)?;
        }
        writeln!(f)?;
        for item in items {
            let state = match item.state {
                State::Holds => "holds        ",
                State::DoesNotHold => "does not hold",
                State::Unclear => "cannot tell  ",
            };
            let gate = item.gate.map(|gate| format!("{gate}: "));
            writeln!(f, "{state}  {}{}", gate.unwrap_or_default(), item.rule)?;
            for about in &item.about {
                writeln!(f, "               - {about}")?;
            }
        }
        writeln!(f)?;
        for gate in gates {
            let name = gate.name;
            let what = match self.found.state_of(name) {
                State::Holds => "success",
                State::DoesNotHold => "failure",
                State::Unclear => "nothing",
            };
            match (&gate.context, &gate.text) {
                (Some(context), Some(text)) if what != "nothing" => {
                    writeln!(f, "{name}: would write {what} to {context}: {text}")?;
                }
                _ => writeln!(f, "{name}: would write nothing")?,
            }
        }
        writeln!(f, "write: not asked for")
    }
}
