//! Stack-based virtual machine.
//!
//! Each call pushes a frame. A frame's locals live in one shared vector,
//! starting at the frame's `base`; slots `0..arity` hold the arguments. The
//! operand stack is shared by all frames.
//!
//! The VM checks every slot, index and stack access, so malformed bytecode
//! (for example a corrupted `.zbc` file) produces an error, not a panic.

use crate::{
    codegen::{Instruction, Program},
    error::{ZvarError, ZvarResult},
    value::Value,
};
use std::io::{BufRead, Write};
use std::rc::Rc;

/// Resource limits that turn runaway programs into errors.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Maximum number of values on the operand stack.
    pub max_stack: usize,
    /// Maximum call depth.
    pub max_frames: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_stack: 1 << 20,
            max_frames: 10_000,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    func: usize,
    return_ip: usize,
    base: usize,
}

pub struct Vm {
    program: Program,
    stack: Vec<Value>,
    locals: Vec<Value>,
    frames: Vec<Frame>,
    ip: usize,
    trace: bool,
    limits: Limits,
}

impl Vm {
    pub fn new(program: Program) -> Self {
        Vm {
            program,
            stack: Vec::new(),
            locals: Vec::new(),
            frames: Vec::new(),
            ip: 0,
            trace: false,
            limits: Limits::default(),
        }
    }

    /// Print every executed instruction and the top of the stack to stderr.
    pub fn set_trace(&mut self, trace: bool) {
        self.trace = trace;
    }

    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    /// Run `main` with standard input and output.
    pub fn run_stdio(&mut self) -> ZvarResult<Vec<Value>> {
        let stdin = std::io::stdin();
        let mut input = stdin.lock();
        let stdout = std::io::stdout();
        let mut output = stdout.lock();
        self.run(Vec::new(), &mut input, &mut output)
    }

    /// Run `main`. `initial` fills main's first slots (used by the REPL).
    /// Returns main's slots when it finishes.
    pub fn run(
        &mut self,
        initial: Vec<Value>,
        input: &mut dyn BufRead,
        output: &mut dyn Write,
    ) -> ZvarResult<Vec<Value>> {
        let main = self.program.main as usize;
        let main_fn = self
            .program
            .functions
            .get(main)
            .ok_or_else(|| ZvarError::runtime("program has no main function"))?;
        let n_locals = main_fn.locals.len();
        if initial.len() > n_locals {
            return Err(ZvarError::runtime(
                "more initial values than main has slots",
            ));
        }
        self.stack.clear();
        self.frames.clear();
        self.locals = initial;
        self.locals.resize(n_locals, Value::Int(0));
        self.frames.push(Frame {
            func: main,
            return_ip: 0,
            base: 0,
        });
        self.ip = main_fn.entry as usize;
        let result = self.execute(input, output);
        output.flush()?;
        result
    }

    fn execute(
        &mut self,
        input: &mut dyn BufRead,
        output: &mut dyn Write,
    ) -> ZvarResult<Vec<Value>> {
        loop {
            let Some(instruction) = self.program.code.get(self.ip).cloned() else {
                return Err(self.fail("execution ran past the end of the code"));
            };
            if self.trace {
                self.print_trace(&instruction);
            }
            self.ip += 1;

            match instruction {
                Instruction::Push(v) => self.push(v)?,
                Instruction::Pop => {
                    self.pop()?;
                }
                Instruction::Load(slot) => {
                    let index = self.slot_index(slot)?;
                    let value = self.locals[index].clone();
                    self.push(value)?;
                }
                Instruction::Take(slot) => {
                    let index = self.slot_index(slot)?;
                    let value = std::mem::replace(&mut self.locals[index], Value::Int(0));
                    self.push(value)?;
                }
                Instruction::Store(slot) => {
                    let value = self.pop()?;
                    let index = self.slot_index(slot)?;
                    self.locals[index] = value;
                }
                Instruction::Add => {
                    let (a, b) = self.pop2()?;
                    let r = match (a, b) {
                        (Value::Int(a), Value::Int(b)) => {
                            Value::Int(a.checked_add(b).ok_or_else(|| self.overflow())?)
                        }
                        (Value::Str(a), Value::Str(b)) => Value::Str(a + &b),
                        (Value::Array(mut a), Value::Array(b)) => {
                            Rc::make_mut(&mut a).extend(b.iter().cloned());
                            Value::Array(a)
                        }
                        (a, b) => return Err(self.type_error("+", &a, &b)),
                    };
                    self.push(r)?;
                }
                Instruction::Sub => self.int_op("-", i64::checked_sub)?,
                Instruction::Mul => self.int_op("*", i64::checked_mul)?,
                Instruction::Div => {
                    if matches!(self.stack.last(), Some(Value::Int(0))) {
                        return Err(self.fail("division by zero"));
                    }
                    self.int_op("/", i64::checked_div)?
                }
                Instruction::Mod => {
                    if matches!(self.stack.last(), Some(Value::Int(0))) {
                        return Err(self.fail("remainder by zero"));
                    }
                    self.int_op("%", i64::checked_rem)?
                }
                Instruction::Neg => match self.pop()? {
                    Value::Int(n) => {
                        let r = n.checked_neg().ok_or_else(|| self.overflow())?;
                        self.push(Value::Int(r))?
                    }
                    other => {
                        return Err(self.fail(format!("cannot negate a {}", other.type_name())))
                    }
                },
                Instruction::Not => match self.pop()? {
                    Value::Bool(b) => self.push(Value::Bool(!b))?,
                    other => {
                        return Err(self.fail(format!("cannot apply ! to a {}", other.type_name())))
                    }
                },
                Instruction::Eq => {
                    let (a, b) = self.pop2()?;
                    self.push(Value::Bool(a == b))?
                }
                Instruction::Ne => {
                    let (a, b) = self.pop2()?;
                    self.push(Value::Bool(a != b))?
                }
                Instruction::Lt => self.compare("<", |o| o.is_lt())?,
                Instruction::Gt => self.compare(">", |o| o.is_gt())?,
                Instruction::Le => self.compare("<=", |o| o.is_le())?,
                Instruction::Ge => self.compare(">=", |o| o.is_ge())?,
                Instruction::MakeArray(n) => {
                    let items = self.pop_n(n as usize)?;
                    self.push(Value::array(items))?
                }
                Instruction::Index => {
                    let index = self.pop_int()?;
                    let container = self.pop()?;
                    let value = match container {
                        Value::Array(items) => {
                            let i = self.check_index(index, items.len())?;
                            items[i].clone()
                        }
                        Value::Str(s) => {
                            let count = s.chars().count();
                            let i = self.check_index(index, count)?;
                            Value::Str(s.chars().nth(i).expect("checked index").to_string())
                        }
                        other => {
                            return Err(
                                self.fail(format!("cannot index into a {}", other.type_name()))
                            )
                        }
                    };
                    self.push(value)?
                }
                Instruction::SetIndex { slot, depth } => {
                    let value = self.pop()?;
                    let raw = self.pop_n(depth as usize)?;
                    let mut indices = Vec::with_capacity(raw.len());
                    for v in raw {
                        match v {
                            Value::Int(n) => indices.push(n),
                            other => {
                                return Err(self.fail(format!(
                                    "index must be an int, found {}",
                                    other.type_name()
                                )))
                            }
                        }
                    }
                    let index = self.slot_index(slot)?;
                    if let Err(message) = set_path(&mut self.locals[index], &indices, value) {
                        return Err(self.fail(message));
                    }
                }
                Instruction::Jump(target) => self.ip = target as usize,
                Instruction::JumpIfFalse(target) => match self.pop()? {
                    Value::Bool(false) => self.ip = target as usize,
                    Value::Bool(true) => {}
                    other => {
                        return Err(self.fail(format!(
                            "condition must be a bool, found {}",
                            other.type_name()
                        )))
                    }
                },
                Instruction::Call(index) => self.call(index as usize)?,
                Instruction::Return => {
                    if let Some(locals) = self.return_from(None)? {
                        return Ok(locals);
                    }
                }
                Instruction::ReturnValue => {
                    let value = self.pop()?;
                    if let Some(locals) = self.return_from(Some(value))? {
                        return Ok(locals);
                    }
                }
                Instruction::Print => {
                    let value = self.pop()?;
                    writeln!(output, "{}", value)?;
                }
                Instruction::Read => {
                    output.flush()?;
                    let mut line = String::new();
                    input.read_line(&mut line)?;
                    if line.ends_with('\n') {
                        line.pop();
                        if line.ends_with('\r') {
                            line.pop();
                        }
                    }
                    self.push(Value::Str(line))?
                }
                Instruction::Len => {
                    let n = match self.pop()? {
                        Value::Str(s) => s.chars().count(),
                        Value::Array(items) => items.len(),
                        other => {
                            return Err(
                                self.fail(format!("len of a {} is undefined", other.type_name()))
                            )
                        }
                    };
                    self.push(Value::Int(n as i64))?
                }
                Instruction::ArrayPush => {
                    let item = self.pop()?;
                    match self.pop()? {
                        Value::Array(mut items) => {
                            Rc::make_mut(&mut items).push(item);
                            self.push(Value::Array(items))?
                        }
                        other => {
                            return Err(
                                self.fail(format!("cannot push onto a {}", other.type_name()))
                            )
                        }
                    }
                }
                Instruction::ToInt => {
                    let n = match self.pop()? {
                        Value::Int(n) => n,
                        Value::Bool(b) => b as i64,
                        Value::Str(s) => match s.trim().parse::<i64>() {
                            Ok(n) => n,
                            Err(_) => {
                                return Err(self.fail(format!(
                                    "cannot convert \"{}\" to int",
                                    crate::value::escape(&s)
                                )))
                            }
                        },
                        other => {
                            return Err(
                                self.fail(format!("cannot convert a {} to int", other.type_name()))
                            )
                        }
                    };
                    self.push(Value::Int(n))?
                }
                Instruction::ToStr => {
                    let v = self.pop()?;
                    self.push(Value::Str(v.to_string()))?
                }
            }
        }
    }

    // ---- frames ----

    fn frame(&self) -> Frame {
        *self
            .frames
            .last()
            .expect("at least one frame while running")
    }

    fn call(&mut self, index: usize) -> ZvarResult<()> {
        let Some(f) = self.program.functions.get(index) else {
            return Err(self.fail(format!("call to unknown function {}", index)));
        };
        let (arity, n_locals, entry) = (f.arity as usize, f.locals.len(), f.entry as usize);
        if self.frames.len() >= self.limits.max_frames {
            let name = f.name.clone();
            return Err(self.fail(format!(
                "call depth limit ({}) exceeded while calling {}; is the recursion unbounded?",
                self.limits.max_frames, name
            )));
        }
        let args = self.pop_n(arity)?;
        let base = self.locals.len();
        self.locals.extend(args);
        self.locals.resize(base + n_locals, Value::Int(0));
        self.frames.push(Frame {
            func: index,
            return_ip: self.ip,
            base,
        });
        self.ip = entry;
        Ok(())
    }

    /// Pop the current frame. Returns main's locals if main just returned.
    fn return_from(&mut self, value: Option<Value>) -> ZvarResult<Option<Vec<Value>>> {
        let frame = self.frames.pop().expect("frame to return from");
        if self.frames.is_empty() {
            return Ok(Some(self.locals.split_off(frame.base)));
        }
        self.locals.truncate(frame.base);
        self.ip = frame.return_ip;
        if let Some(value) = value {
            self.push(value)?;
        }
        Ok(None)
    }

    fn slot_index(&self, slot: u32) -> ZvarResult<usize> {
        let frame = self.frame();
        let n_locals = self.program.functions[frame.func].locals.len();
        if slot as usize >= n_locals {
            return Err(self.fail(format!("invalid local slot {}", slot)));
        }
        Ok(frame.base + slot as usize)
    }

    // ---- stack ----

    fn push(&mut self, value: Value) -> ZvarResult<()> {
        if self.stack.len() >= self.limits.max_stack {
            return Err(self.fail("operand stack overflow"));
        }
        self.stack.push(value);
        Ok(())
    }

    fn pop(&mut self) -> ZvarResult<Value> {
        self.stack
            .pop()
            .ok_or_else(|| self.fail("operand stack underflow"))
    }

    fn pop2(&mut self) -> ZvarResult<(Value, Value)> {
        let b = self.pop()?;
        let a = self.pop()?;
        Ok((a, b))
    }

    fn pop_n(&mut self, n: usize) -> ZvarResult<Vec<Value>> {
        if self.stack.len() < n {
            return Err(self.fail("operand stack underflow"));
        }
        let at = self.stack.len() - n;
        Ok(self.stack.split_off(at))
    }

    fn pop_int(&mut self) -> ZvarResult<i64> {
        match self.pop()? {
            Value::Int(n) => Ok(n),
            other => Err(self.fail(format!("expected an int, found {}", other.type_name()))),
        }
    }

    fn int_op(&mut self, symbol: &str, op: fn(i64, i64) -> Option<i64>) -> ZvarResult<()> {
        let (a, b) = self.pop2()?;
        match (&a, &b) {
            (Value::Int(x), Value::Int(y)) => {
                let r = op(*x, *y).ok_or_else(|| self.overflow())?;
                self.push(Value::Int(r))
            }
            _ => Err(self.type_error(symbol, &a, &b)),
        }
    }

    fn compare(&mut self, symbol: &str, test: fn(std::cmp::Ordering) -> bool) -> ZvarResult<()> {
        let (a, b) = self.pop2()?;
        let ordering = match (&a, &b) {
            (Value::Int(x), Value::Int(y)) => x.cmp(y),
            (Value::Str(x), Value::Str(y)) => x.cmp(y),
            _ => return Err(self.type_error(symbol, &a, &b)),
        };
        self.push(Value::Bool(test(ordering)))
    }

    fn check_index(&self, index: i64, len: usize) -> ZvarResult<usize> {
        if index < 0 || index as u64 >= len as u64 {
            return Err(self.fail(format!(
                "index {} is out of bounds for length {}",
                index, len
            )));
        }
        Ok(index as usize)
    }

    // ---- errors and tracing ----

    /// Runtime error located at the instruction that just executed.
    fn fail(&self, message: impl Into<String>) -> ZvarError {
        let ip = self.ip.saturating_sub(1);
        let function = self
            .frames
            .last()
            .and_then(|f| self.program.functions.get(f.func))
            .map(|f| f.name.clone());
        let span = self
            .program
            .spans
            .get(ip)
            .copied()
            .filter(|s| !s.is_unknown());
        ZvarError::Runtime {
            message: message.into(),
            function,
            span,
        }
    }

    fn overflow(&self) -> ZvarError {
        self.fail("integer overflow")
    }

    fn type_error(&self, op: &str, a: &Value, b: &Value) -> ZvarError {
        self.fail(format!(
            "operator '{}' cannot be applied to {} and {}",
            op,
            a.type_name(),
            b.type_name()
        ))
    }

    fn print_trace(&self, instruction: &Instruction) {
        let name = self
            .frames
            .last()
            .and_then(|f| self.program.functions.get(f.func))
            .map_or("?", |f| f.name.as_str());
        let top: Vec<String> = self.stack.iter().rev().take(4).map(Value::repr).collect();
        eprintln!(
            "[{:>5} {:04}] {:<24} stack(top first): [{}]",
            name,
            self.ip,
            instruction.to_string(),
            top.join(", ")
        );
    }
}

/// Assign `value` to `target[i1][i2]...`.
fn set_path(target: &mut Value, indices: &[i64], value: Value) -> Result<(), String> {
    let Some((&first, rest)) = indices.split_first() else {
        *target = value;
        return Ok(());
    };
    match target {
        Value::Array(items) => {
            let len = items.len();
            if first < 0 || first as u64 >= len as u64 {
                return Err(format!(
                    "index {} is out of bounds for length {}",
                    first, len
                ));
            }
            set_path(&mut Rc::make_mut(items)[first as usize], rest, value)
        }
        other => Err(format!("cannot index into a {}", other.type_name())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::FunctionCode;
    use crate::span::Span;

    fn run_source(source: &str, input: &str) -> Result<String, String> {
        let program = crate::compile(source).map_err(|e| e.to_string())?;
        let mut vm = Vm::new(program);
        let mut out = Vec::new();
        vm.run(Vec::new(), &mut input.as_bytes(), &mut out)
            .map_err(|e| e.to_string())?;
        Ok(String::from_utf8(out).unwrap())
    }

    fn output(source: &str) -> String {
        run_source(source, "").expect("runs")
    }

    fn runtime_error(source: &str) -> String {
        run_source(source, "").expect_err("fails")
    }

    #[test]
    fn calls_bind_arguments_to_parameter_slots() {
        // KI-002: the second function's parameter is not in slot 0 of a
        // global table; it must still receive the argument.
        let src = "fn f$0(v$0 int) -> int { ret v$0; }\n\
                   fn f$1(v$1 int) -> int { ret v$1 * 10; }\n\
                   main { print(f$1(7)); }";
        assert_eq!(output(src), "70\n");
    }

    #[test]
    fn recursion_keeps_each_frame_separate() {
        // KI-003: locals of the caller survive recursive calls.
        let src = "fn f$0(v$0 int) -> int {\n\
                     int v$1 = v$0 * 2;\n\
                     if (v$0 > 0) { int v$2 = f$0(v$0 - 1); }\n\
                     ret v$1;\n\
                   }\n\
                   main { print(f$0(3)); int v$0 = 5; int v$1 = f$0(1); print(v$0); }";
        assert_eq!(output(src), "6\n5\n");
        let fib = "fn f$0(v$1 int) -> int { if (v$1 <= 1) { ret v$1; } ret f$0(v$1 - 1) + f$0(v$1 - 2); }\n\
                   main { print(f$0(15)); }";
        assert_eq!(output(fib), "610\n");
    }

    #[test]
    fn void_calls_leave_the_caller_stack_alone() {
        // KI-016
        let src = "fn f$0() { ret; } fn f$1() -> int { f$0(); ret 2; }\n\
                   main { int v$0 = 5; print(v$0 + f$1()); }";
        assert_eq!(output(src), "7\n");
    }

    #[test]
    fn short_circuits_logical_operators() {
        // KI-014: the right side would divide by zero.
        let src = "main { int v$0 = 0; print(v$0 != 0 && 10 / v$0 > 1); print(v$0 == 0 || 10 / v$0 > 1); }";
        assert_eq!(output(src), "false\ntrue\n");
    }

    #[test]
    fn runs_loops_with_break_and_continue() {
        let src = "main { int v$0 = 0; int v$1 = 0;\n\
                   while (true) { v$0 += 1; if (v$0 > 10) { break; } if (v$0 % 2 == 0) { continue; } v$1 += v$0; }\n\
                   print(v$1); }";
        assert_eq!(output(src), "25\n");
    }

    #[test]
    fn evaluates_arithmetic_and_strings() {
        assert_eq!(
            output("main { print(-7 / 2); print(-7 % 3); print(2 + 3 * 4); }"),
            "-3\n-1\n14\n"
        );
        assert_eq!(output("main { str v$0 = \"ab\"; v$0 += \"c\"; print(v$0 + str(1)); print(len(\"café\")); print(\"héllo\"[1]); }"), "abc1\n4\né\n");
        assert_eq!(
            output("main { print(\"a\" < \"b\"); print(int(\" 42 \") + 1); print(int(true)); }"),
            "true\n43\n1\n"
        );
    }

    #[test]
    fn works_with_arrays() {
        let src = "main {\n\
                   int[][] v$0 = [[1, 2], [3]];\n\
                   v$0[0][1] = 20;\n\
                   v$0[1] = push(v$0[1], 4);\n\
                   v$0[1][0] += 10;\n\
                   print(v$0);\n\
                   print(len(v$0[1]));\n\
                   print([1] + [2, 3]);\n\
                   int[] v$1 = v$0[0];\n\
                   v$1[0] = 99;\n\
                   print(v$0[0][0]);\n\
                   print([\"a\"] == [\"a\"]);\n\
                   }";
        assert_eq!(output(src), "[[1, 20], [13, 4]]\n2\n[1, 2, 3]\n1\ntrue\n");
    }

    #[test]
    fn reads_input_lines() {
        let src = "main { str v$0 = read(); str v$1 = read(); str v$2 = read(); print(v$1 + v$0); print(len(v$2)); }";
        assert_eq!(run_source(src, "a\r\nb\n").unwrap(), "ba\n0\n");
    }

    #[test]
    fn reports_runtime_errors_with_location() {
        assert_eq!(
            runtime_error("main {\n  int v$0 = 0;\n  print(1 / v$0);\n}"),
            "runtime error in main at 3:9: division by zero"
        );
        assert!(runtime_error("main { print(5 % 0); }").contains("remainder by zero"));
        assert!(
            runtime_error("main { print(9223372036854775807 + 1); }").contains("integer overflow")
        );
        assert!(runtime_error("main { int[] v$0 = [1]; print(v$0[3]); }")
            .contains("index 3 is out of bounds for length 1"));
        assert!(runtime_error("main { int[] v$0 = []; v$0[-1] = 2; }")
            .contains("index -1 is out of bounds for length 0"));
        assert!(
            runtime_error("main { print(int(\"x1\")); }").contains("cannot convert \"x1\" to int")
        );
        assert!(
            runtime_error("fn f$2() -> int { ret f$2(); } main { print(f$2()); }")
                .contains("call depth limit (10000) exceeded while calling f$2")
        );
    }

    #[test]
    fn returns_main_locals_and_accepts_initial_values() {
        let program = crate::compile("main { int v$0 = 41; v$0 += 1; }").unwrap();
        let mut vm = Vm::new(program);
        let locals = vm.run(vec![], &mut "".as_bytes(), &mut Vec::new()).unwrap();
        assert_eq!(locals, vec![Value::Int(42)]);
    }

    #[test]
    fn malformed_programs_fail_cleanly() {
        let program = Program {
            code: vec![Instruction::Add, Instruction::Load(9), Instruction::Return],
            spans: vec![Span::default(); 3],
            functions: vec![FunctionCode {
                name: "main".into(),
                entry: 0,
                arity: 0,
                locals: vec![],
            }],
            main: 0,
        };
        let mut vm = Vm::new(program);
        let err = vm
            .run(vec![], &mut "".as_bytes(), &mut Vec::new())
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "runtime error in main: operand stack underflow"
        );
    }

    #[test]
    fn limits_are_configurable_and_trace_does_not_change_output() {
        let program = crate::compile("main { print([1, 2, 3]); }").unwrap();
        let mut vm = Vm::new(program);
        vm.set_limits(Limits {
            max_stack: 2,
            max_frames: 10,
        });
        let err = vm
            .run(vec![], &mut "".as_bytes(), &mut Vec::new())
            .unwrap_err();
        assert!(err.to_string().contains("operand stack overflow"));

        let program = crate::compile("main { print(1); }").unwrap();
        let mut vm = Vm::new(program);
        vm.set_trace(true);
        let mut out = Vec::new();
        vm.run(vec![], &mut "".as_bytes(), &mut out).unwrap();
        assert_eq!(out, b"1\n");
    }
}
