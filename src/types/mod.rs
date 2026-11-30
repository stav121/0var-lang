//! Static types and entity kinds.

pub mod entity;

pub use entity::EntityKind;

use std::fmt;

/// A static type.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    Int,
    Str,
    Bool,
    Array(Box<Type>),
    /// Result of a function or built-in that returns nothing.
    Void,
    /// Not known yet: the element type of `[]`, or the type of an expression
    /// that already produced an error. Compatible with every type, which stops
    /// one mistake from causing a cascade of follow-up errors.
    Unknown,
}

impl Type {
    pub fn array_of(elem: Type) -> Type {
        Type::Array(Box::new(elem))
    }

    /// True if a value of type `actual` can be stored where `self` is expected.
    pub fn accepts(&self, actual: &Type) -> bool {
        match (self, actual) {
            (Type::Unknown, _) | (_, Type::Unknown) => true,
            (Type::Array(a), Type::Array(b)) => a.accepts(b),
            (a, b) => a == b,
        }
    }

    /// The more specific of two compatible types (`int[]` over `?[]`).
    pub fn unify(&self, other: &Type) -> Type {
        match (self, other) {
            (Type::Unknown, t) | (t, Type::Unknown) => t.clone(),
            (Type::Array(a), Type::Array(b)) => Type::array_of(a.unify(b)),
            (a, _) => a.clone(),
        }
    }

    pub fn is_array(&self) -> bool {
        matches!(self, Type::Array(_))
    }

    pub fn element(&self) -> Option<&Type> {
        match self {
            Type::Array(elem) => Some(elem),
            _ => None,
        }
    }

    pub fn contains_unknown(&self) -> bool {
        match self {
            Type::Unknown => true,
            Type::Array(elem) => elem.contains_unknown(),
            _ => false,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Int => write!(f, "int"),
            Type::Str => write!(f, "str"),
            Type::Bool => write!(f, "bool"),
            Type::Array(elem) => write!(f, "{}[]", elem),
            Type::Void => write!(f, "void"),
            Type::Unknown => write!(f, "?"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_nested_arrays() {
        let t = Type::array_of(Type::array_of(Type::Int));
        assert_eq!(t.to_string(), "int[][]");
    }

    #[test]
    fn unknown_is_compatible_and_unifies_away() {
        let empty = Type::array_of(Type::Unknown);
        let ints = Type::array_of(Type::Int);
        assert!(ints.accepts(&empty));
        assert!(empty.accepts(&ints));
        assert_eq!(empty.unify(&ints), ints);
        assert!(!Type::Int.accepts(&Type::Str));
        assert!(!ints.accepts(&Type::array_of(Type::Str)));
    }
}
