//! Entity kinds: the three prefixes that replace names.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EntityKind {
    /// `v$N`: a variable or parameter.
    Variable,
    /// `c$N`: a constant.
    Constant,
    /// `f$N`: a function.
    Function,
}

impl EntityKind {
    pub fn prefix(self) -> char {
        match self {
            EntityKind::Variable => 'v',
            EntityKind::Constant => 'c',
            EntityKind::Function => 'f',
        }
    }

    /// Full entity name, for example `v$3`.
    pub fn name(self, number: u32) -> String {
        format!("{}${}", self.prefix(), number)
    }
}

impl fmt::Display for EntityKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntityKind::Variable => write!(f, "variable"),
            EntityKind::Constant => write!(f, "constant"),
            EntityKind::Function => write!(f, "function"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_names_from_prefix_and_number() {
        assert_eq!(EntityKind::Variable.name(0), "v$0");
        assert_eq!(EntityKind::Constant.name(12), "c$12");
        assert_eq!(EntityKind::Function.name(3), "f$3");
        assert_eq!(EntityKind::Constant.to_string(), "constant");
    }
}
