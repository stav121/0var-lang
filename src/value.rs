//! Runtime values, shared by the code generator (literals inside
//! instructions) and the virtual machine.

use std::fmt;
use std::rc::Rc;

/// A runtime value.
///
/// Arrays have value semantics in the language: assigning or passing an
/// array behaves like a copy. They are stored behind an `Rc` and copied only
/// when a shared array is modified (copy-on-write), so reading, passing and
/// indexing an array does not copy its elements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Int(i64),
    Str(String),
    Bool(bool),
    Array(Rc<Vec<Value>>),
}

impl Value {
    pub fn array(items: Vec<Value>) -> Value {
        Value::Array(Rc::new(items))
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "int",
            Value::Str(_) => "str",
            Value::Bool(_) => "bool",
            Value::Array(_) => "array",
        }
    }

    /// Representation used inside arrays: strings are quoted and escaped so
    /// that `["a, b"]` and `["a", "b"]` print differently.
    pub fn repr(&self) -> String {
        match self {
            Value::Str(s) => format!("\"{}\"", escape(s)),
            other => other.to_string(),
        }
    }
}

/// Escape a string the way a 0var string literal would be written.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(n) => write!(f, "{}", n),
            Value::Str(s) => write!(f, "{}", s),
            Value::Bool(b) => write!(f, "{}", b),
            Value::Array(items) => {
                write!(f, "[")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", item.repr())?;
                }
                write!(f, "]")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_scalars_plainly_and_quotes_strings_in_arrays() {
        assert_eq!(Value::Int(-3).to_string(), "-3");
        assert_eq!(Value::Str("hi".into()).to_string(), "hi");
        assert_eq!(Value::Bool(true).to_string(), "true");
        let arr = Value::array(vec![
            Value::Str("a\"b".into()),
            Value::array(vec![Value::Int(1)]),
        ]);
        assert_eq!(arr.to_string(), "[\"a\\\"b\", [1]]");
        assert_eq!(Value::array(vec![]).to_string(), "[]");
    }
}
