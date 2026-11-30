//! Bytecode instructions and the compiled program.

use crate::{span::Span, value::Value};
use std::fmt;

/// One VM instruction. Stack effects are written `before -> after`, top of
/// stack on the right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Instruction {
    /// `-> v`
    Push(Value),
    /// `v ->`
    Pop,
    /// `-> local[slot]`
    Load(u32),
    /// `v ->`, stores into `local[slot]`
    Store(u32),
    /// `-> local[slot]`, moving the value out and leaving a placeholder.
    /// Emitted for `v = push(v, x)` and `v op= e` when `e` does not read `v`,
    /// so growing a string or array in a loop does not copy it every time.
    Take(u32),
    /// `a b -> a+b` (int addition, string or array concatenation)
    Add,
    /// `a b -> a-b`
    Sub,
    /// `a b -> a*b`
    Mul,
    /// `a b -> a/b` (truncates toward zero)
    Div,
    /// `a b -> a%b` (sign follows `a`)
    Mod,
    /// `a -> -a`
    Neg,
    /// `a -> !a`
    Not,
    /// `a b -> a==b`
    Eq,
    /// `a b -> a!=b`
    Ne,
    /// `a b -> a<b`
    Lt,
    /// `a b -> a>b`
    Gt,
    /// `a b -> a<=b`
    Le,
    /// `a b -> a>=b`
    Ge,
    /// `x1 .. xn -> [x1, .., xn]`
    MakeArray(u32),
    /// `container index -> element`
    Index,
    /// `i1 .. i_depth value ->`, sets `local[slot][i1]..[i_depth] = value`
    SetIndex { slot: u32, depth: u32 },
    /// Continue at the given instruction.
    Jump(u32),
    /// `cond ->`, jumps if `cond` is false.
    JumpIfFalse(u32),
    /// `arg1 .. argn -> result?`, calls the function with this index.
    Call(u32),
    /// Return without a value.
    Return,
    /// `v ->` in the callee, `-> v` in the caller.
    ReturnValue,
    /// `v ->`, writes `v` and a newline.
    Print,
    /// `-> line`, reads one line from input.
    Read,
    /// `v -> length`
    Len,
    /// `array x -> array'`
    ArrayPush,
    /// `v -> int`
    ToInt,
    /// `v -> str`
    ToStr,
}

impl fmt::Display for Instruction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Instruction::*;
        match self {
            Push(v) => write!(f, "PUSH {}", v.repr()),
            Pop => write!(f, "POP"),
            Load(s) => write!(f, "LOAD {}", s),
            Store(s) => write!(f, "STORE {}", s),
            Take(s) => write!(f, "TAKE {}", s),
            Add => write!(f, "ADD"),
            Sub => write!(f, "SUB"),
            Mul => write!(f, "MUL"),
            Div => write!(f, "DIV"),
            Mod => write!(f, "MOD"),
            Neg => write!(f, "NEG"),
            Not => write!(f, "NOT"),
            Eq => write!(f, "EQ"),
            Ne => write!(f, "NE"),
            Lt => write!(f, "LT"),
            Gt => write!(f, "GT"),
            Le => write!(f, "LE"),
            Ge => write!(f, "GE"),
            MakeArray(n) => write!(f, "MAKE_ARRAY {}", n),
            Index => write!(f, "INDEX"),
            SetIndex { slot, depth } => write!(f, "SET_INDEX {} {}", slot, depth),
            Jump(t) => write!(f, "JUMP {}", t),
            JumpIfFalse(t) => write!(f, "JUMP_IF_FALSE {}", t),
            Call(i) => write!(f, "CALL {}", i),
            Return => write!(f, "RETURN"),
            ReturnValue => write!(f, "RETURN_VALUE"),
            Print => write!(f, "PRINT"),
            Read => write!(f, "READ"),
            Len => write!(f, "LEN"),
            ArrayPush => write!(f, "ARRAY_PUSH"),
            ToInt => write!(f, "TO_INT"),
            ToStr => write!(f, "TO_STR"),
        }
    }
}

/// Code and metadata for one function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionCode {
    /// `f$N` or `main`.
    pub name: String,
    /// Index of the first instruction.
    pub entry: u32,
    /// Number of parameters; they occupy slots `0..arity`.
    pub arity: u32,
    /// Name of each local slot (`v$3`, `c$0`, or `tmp0` for compiler
    /// temporaries). The length is the number of slots.
    pub locals: Vec<String>,
}

/// A compiled program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub code: Vec<Instruction>,
    /// Source position of each instruction (same length as `code`).
    pub spans: Vec<Span>,
    pub functions: Vec<FunctionCode>,
    /// Index of `main` in `functions`.
    pub main: u32,
}

impl Program {
    /// Check internal consistency. The VM relies on this for programs loaded
    /// from files, so a corrupt file produces an error instead of a crash.
    pub fn validate(&self) -> Result<(), String> {
        let code_len = self.code.len() as u32;
        if self.spans.len() != self.code.len() {
            return Err("span table length does not match code length".into());
        }
        if self.main as usize >= self.functions.len() {
            return Err(format!("main index {} is out of range", self.main));
        }
        for f in &self.functions {
            if f.entry >= code_len {
                return Err(format!("function {} starts outside the code", f.name));
            }
            if f.arity as usize > f.locals.len() {
                return Err(format!(
                    "function {} has more parameters than slots",
                    f.name
                ));
            }
        }
        for (i, instr) in self.code.iter().enumerate() {
            match instr {
                Instruction::Jump(t) | Instruction::JumpIfFalse(t) if *t > code_len => {
                    return Err(format!("instruction {} jumps outside the code", i));
                }
                Instruction::Call(f) if *f as usize >= self.functions.len() => {
                    return Err(format!("instruction {} calls unknown function {}", i, f));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Function that contains instruction `ip` (the one with the greatest
    /// entry not after `ip`).
    pub fn function_at(&self, ip: usize) -> Option<&FunctionCode> {
        self.functions
            .iter()
            .filter(|f| f.entry as usize <= ip)
            .max_by_key(|f| f.entry)
    }

    /// Human-readable listing, one function at a time, with local names next
    /// to slot operands.
    pub fn disassemble(&self) -> String {
        let mut out = String::new();
        let mut order: Vec<usize> = (0..self.functions.len()).collect();
        order.sort_by_key(|&i| self.functions[i].entry);
        for (pos, &index) in order.iter().enumerate() {
            let f = &self.functions[index];
            let end = order
                .get(pos + 1)
                .map_or(self.code.len(), |&next| self.functions[next].entry as usize);
            out.push_str(&format!(
                "== {} (index {}, {} param{}, {} slot{}) ==\n",
                f.name,
                index,
                f.arity,
                if f.arity == 1 { "" } else { "s" },
                f.locals.len(),
                if f.locals.len() == 1 { "" } else { "s" },
            ));
            for ip in f.entry as usize..end {
                let instr = &self.code[ip];
                let comment = match instr {
                    Instruction::Load(s)
                    | Instruction::Store(s)
                    | Instruction::Take(s)
                    | Instruction::SetIndex { slot: s, .. } => {
                        f.locals.get(*s as usize).cloned().unwrap_or_default()
                    }
                    Instruction::Call(i) => self
                        .functions
                        .get(*i as usize)
                        .map(|g| g.name.clone())
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                let line = self.spans.get(ip).map_or(0, |s| s.line);
                let text = instr.to_string();
                if comment.is_empty() {
                    out.push_str(&format!("{:04}  {:<24} ; line {}\n", ip, text, line));
                } else {
                    out.push_str(&format!(
                        "{:04}  {:<24} ; {}, line {}\n",
                        ip, text, comment, line
                    ));
                }
            }
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny() -> Program {
        Program {
            code: vec![
                Instruction::Push(Value::Int(1)),
                Instruction::Store(0),
                Instruction::Return,
            ],
            spans: vec![Span::new(0, 1, 1, 1); 3],
            functions: vec![FunctionCode {
                name: "main".into(),
                entry: 0,
                arity: 0,
                locals: vec!["v$7".into()],
            }],
            main: 0,
        }
    }

    #[test]
    fn disassembly_shows_entity_names_for_slots() {
        let text = tiny().disassemble();
        assert!(text.contains("== main (index 0, 0 params, 1 slot) =="));
        assert!(text.contains("STORE 0"));
        assert!(text.contains("; v$7, line 1"));
    }

    #[test]
    fn validation_rejects_bad_targets() {
        assert!(tiny().validate().is_ok());
        let mut bad = tiny();
        bad.code[2] = Instruction::Jump(99);
        assert!(bad.validate().is_err());
        let mut bad = tiny();
        bad.code[2] = Instruction::Call(5);
        assert!(bad.validate().is_err());
        let mut bad = tiny();
        bad.main = 3;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn displays_instructions() {
        assert_eq!(
            Instruction::Push(Value::Str("a".into())).to_string(),
            "PUSH \"a\""
        );
        assert_eq!(
            Instruction::SetIndex { slot: 2, depth: 1 }.to_string(),
            "SET_INDEX 2 1"
        );
    }
}
