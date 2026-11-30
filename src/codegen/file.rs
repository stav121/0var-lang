//! Bytecode file format (`.zbc`).
//!
//! Layout, all integers little-endian:
//!
//! ```text
//! magic      4 bytes  "ZVBC"
//! version    u16      FORMAT_VERSION
//! main       u32      index of main in the function table
//! functions  u32 count, then per function:
//!              name str, entry u32, arity u32, locals u32 count + str each
//! code       u32 count, then per instruction: opcode u8 + operands
//! lines      u32 count (= code count), then per instruction: line u32, column u32
//! ```
//!
//! Opcodes are listed in `Writer::instruction`; instructions with an operand
//! store it as u32 (`SetIndex` stores two).
//!
//! `str` is a u32 byte length followed by UTF-8 bytes. A value is a tag byte
//! (0 int i64, 1 str, 2 bool u8, 3 array u32 count + values).

use super::instruction::{FunctionCode, Instruction, Program};
use crate::{error::ZvarError, span::Span, value::Value};

pub const MAGIC: &[u8; 4] = b"ZVBC";
pub const FORMAT_VERSION: u16 = 1;
/// Conventional extension for bytecode files.
pub const EXTENSION: &str = "zbc";

pub fn encode(program: &Program) -> Vec<u8> {
    let mut w = Writer { buf: Vec::new() };
    w.buf.extend_from_slice(MAGIC);
    w.u16(FORMAT_VERSION);
    w.u32(program.main);
    w.u32(program.functions.len() as u32);
    for f in &program.functions {
        w.str(&f.name);
        w.u32(f.entry);
        w.u32(f.arity);
        w.u32(f.locals.len() as u32);
        for name in &f.locals {
            w.str(name);
        }
    }
    w.u32(program.code.len() as u32);
    for instr in &program.code {
        w.instruction(instr);
    }
    w.u32(program.spans.len() as u32);
    for span in &program.spans {
        w.u32(span.line);
        w.u32(span.column);
    }
    w.buf
}

pub fn decode(bytes: &[u8]) -> Result<Program, ZvarError> {
    let mut r = Reader { bytes, pos: 0 };
    let magic = r.take(4)?;
    if magic != MAGIC {
        return Err(ZvarError::Bytecode(
            "not a 0var bytecode file (bad magic number)".into(),
        ));
    }
    let version = r.u16()?;
    if version != FORMAT_VERSION {
        return Err(ZvarError::Bytecode(format!(
            "unsupported format version {} (this build reads version {})",
            version, FORMAT_VERSION
        )));
    }
    let main = r.u32()?;
    let n_functions = r.count()?;
    let mut functions = Vec::with_capacity(n_functions);
    for _ in 0..n_functions {
        let name = r.str()?;
        let entry = r.u32()?;
        let arity = r.u32()?;
        let n_locals = r.count()?;
        let mut locals = Vec::with_capacity(n_locals);
        for _ in 0..n_locals {
            locals.push(r.str()?);
        }
        functions.push(FunctionCode {
            name,
            entry,
            arity,
            locals,
        });
    }
    let n_code = r.count()?;
    let mut code = Vec::with_capacity(n_code);
    for _ in 0..n_code {
        code.push(r.instruction()?);
    }
    let n_spans = r.count()?;
    let mut spans = Vec::with_capacity(n_spans);
    for _ in 0..n_spans {
        let line = r.u32()?;
        let column = r.u32()?;
        spans.push(Span::new(0, 0, line, column));
    }
    if r.pos != bytes.len() {
        return Err(ZvarError::Bytecode(
            "trailing bytes after the line table".into(),
        ));
    }
    let program = Program {
        code,
        spans,
        functions,
        main,
    };
    program.validate().map_err(ZvarError::Bytecode)?;
    Ok(program)
}

struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
    }
    fn value(&mut self, v: &Value) {
        match v {
            Value::Int(n) => {
                self.u8(0);
                self.i64(*n);
            }
            Value::Str(s) => {
                self.u8(1);
                self.str(s);
            }
            Value::Bool(b) => {
                self.u8(2);
                self.u8(*b as u8);
            }
            Value::Array(items) => {
                self.u8(3);
                self.u32(items.len() as u32);
                for item in items.iter() {
                    self.value(item);
                }
            }
        }
    }
    fn instruction(&mut self, instr: &Instruction) {
        use Instruction::*;
        let (op, operand): (u8, Option<u32>) = match instr {
            Push(v) => {
                self.u8(0);
                self.value(v);
                return;
            }
            SetIndex { slot, depth } => {
                self.u8(19);
                self.u32(*slot);
                self.u32(*depth);
                return;
            }
            Pop => (1, None),
            Load(s) => (2, Some(*s)),
            Store(s) => (3, Some(*s)),
            Add => (4, None),
            Sub => (5, None),
            Mul => (6, None),
            Div => (7, None),
            Mod => (8, None),
            Neg => (9, None),
            Not => (10, None),
            Eq => (11, None),
            Ne => (12, None),
            Lt => (13, None),
            Gt => (14, None),
            Le => (15, None),
            Ge => (16, None),
            MakeArray(n) => (17, Some(*n)),
            Index => (18, None),
            Jump(t) => (20, Some(*t)),
            JumpIfFalse(t) => (21, Some(*t)),
            Call(f) => (22, Some(*f)),
            Return => (23, None),
            ReturnValue => (24, None),
            Print => (25, None),
            Read => (26, None),
            Len => (27, None),
            ArrayPush => (28, None),
            ToInt => (29, None),
            ToStr => (30, None),
            Take(s) => (31, Some(*s)),
        };
        self.u8(op);
        if let Some(operand) = operand {
            self.u32(operand);
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ZvarError> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&end| end <= self.bytes.len())
            .ok_or_else(|| ZvarError::Bytecode("file is truncated".into()))?;
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8, ZvarError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, ZvarError> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().expect("2 bytes"),
        ))
    }
    fn u32(&mut self) -> Result<u32, ZvarError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }
    fn i64(&mut self) -> Result<i64, ZvarError> {
        Ok(i64::from_le_bytes(
            self.take(8)?.try_into().expect("8 bytes"),
        ))
    }
    /// A length prefix. Rejects counts larger than the remaining bytes, so a
    /// corrupt count cannot trigger a huge allocation.
    fn count(&mut self) -> Result<usize, ZvarError> {
        let n = self.u32()? as usize;
        if n > self.bytes.len() - self.pos {
            return Err(ZvarError::Bytecode("file is truncated".into()));
        }
        Ok(n)
    }
    fn str(&mut self) -> Result<String, ZvarError> {
        let n = self.count()?;
        let bytes = self.take(n)?;
        String::from_utf8(bytes.to_vec())
            .map_err(|_| ZvarError::Bytecode("string is not valid UTF-8".into()))
    }
    fn value(&mut self) -> Result<Value, ZvarError> {
        Ok(match self.u8()? {
            0 => Value::Int(self.i64()?),
            1 => Value::Str(self.str()?),
            2 => Value::Bool(self.u8()? != 0),
            3 => {
                let n = self.count()?;
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    items.push(self.value()?);
                }
                Value::array(items)
            }
            tag => return Err(ZvarError::Bytecode(format!("unknown value tag {}", tag))),
        })
    }
    fn instruction(&mut self) -> Result<Instruction, ZvarError> {
        use Instruction::*;
        Ok(match self.u8()? {
            0 => Push(self.value()?),
            1 => Pop,
            2 => Load(self.u32()?),
            3 => Store(self.u32()?),
            4 => Add,
            5 => Sub,
            6 => Mul,
            7 => Div,
            8 => Mod,
            9 => Neg,
            10 => Not,
            11 => Eq,
            12 => Ne,
            13 => Lt,
            14 => Gt,
            15 => Le,
            16 => Ge,
            17 => MakeArray(self.u32()?),
            18 => Index,
            19 => SetIndex {
                slot: self.u32()?,
                depth: self.u32()?,
            },
            20 => Jump(self.u32()?),
            21 => JumpIfFalse(self.u32()?),
            22 => Call(self.u32()?),
            23 => Return,
            24 => ReturnValue,
            25 => Print,
            26 => Read,
            27 => Len,
            28 => ArrayPush,
            29 => ToInt,
            30 => ToStr,
            31 => Take(self.u32()?),
            op => return Err(ZvarError::Bytecode(format!("unknown opcode {}", op))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r#"
        fn f$0(v$0 int[]) -> int { ret len(v$0); }
        main {
            int[][] v$1 = [[1, 2], []];
            v$1[0][1] += 5;
            str v$2 = "é\n";
            bool v$3 = true || false;
            print(f$0(push(v$1[0], -7)));
        }
    "#;

    #[test]
    fn round_trips_every_instruction_kind() {
        let program = crate::compile(SOURCE).unwrap();
        let bytes = encode(&program);
        assert_eq!(&bytes[..4], MAGIC);
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded.code, program.code);
        assert_eq!(decoded.functions, program.functions);
        assert_eq!(decoded.main, program.main);
        assert_eq!(decoded.spans[3].line, program.spans[3].line);
    }

    #[test]
    fn rejects_corrupt_files_without_panicking() {
        let bytes = encode(&crate::compile(SOURCE).unwrap());
        assert!(decode(b"nope").is_err());
        assert!(decode(&bytes[..bytes.len() - 3]).is_err());
        let mut bad_version = bytes.clone();
        bad_version[4] = 99;
        assert!(decode(&bad_version)
            .unwrap_err()
            .to_string()
            .contains("unsupported format version 99"));
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode(&trailing).is_err());
        // Flipping any single byte must give an error or a valid program,
        // never a panic.
        for i in 0..bytes.len() {
            let mut corrupt = bytes.clone();
            corrupt[i] ^= 0xFF;
            let _ = decode(&corrupt);
        }
    }
}
