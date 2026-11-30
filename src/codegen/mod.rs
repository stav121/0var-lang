//! Code generation: analysed AST to bytecode.
//!
//! Expects a tree that passed [`crate::sema`], so every entity has a slot and
//! every expression a type. Each function gets its own slot numbering; slots
//! `0..arity` hold the parameters.

pub mod file;
pub mod instruction;

use crate::{
    parser::ast::*,
    sema::ProgramInfo,
    span::Span,
    types::{EntityKind, Type},
    value::Value,
};
pub use instruction::{FunctionCode, Instruction, Program};

/// Generate bytecode for an analysed program.
pub fn generate(program: &crate::parser::ast::Program, info: &ProgramInfo) -> Program {
    let mut gen = Generator {
        code: Vec::new(),
        spans: Vec::new(),
        locals: Vec::new(),
        loops: Vec::new(),
    };
    let mut functions: Vec<Option<FunctionCode>> = vec![None; info.functions.len()];

    for item in &program.items {
        match item {
            Item::Function(f) => {
                let index = f.name.slot.expect("analysed function") as usize;
                let code = gen.function(&info.functions[index], &f.body);
                functions[index] = Some(code);
            }
            Item::Main(m) => {
                if functions[info.main].is_none() {
                    let code = gen.function(info.main_info(), &m.body);
                    functions[info.main] = Some(code);
                }
            }
        }
    }

    Program {
        code: gen.code,
        spans: gen.spans,
        functions: functions
            .into_iter()
            .map(|f| f.expect("every analysed function is generated"))
            .collect(),
        main: info.main as u32,
    }
}

struct LoopCtx {
    start: u32,
    breaks: Vec<usize>,
}

struct Generator {
    code: Vec<Instruction>,
    spans: Vec<Span>,
    /// Slot names of the function being generated.
    locals: Vec<String>,
    loops: Vec<LoopCtx>,
}

impl Generator {
    fn emit(&mut self, instruction: Instruction, span: Span) -> usize {
        self.code.push(instruction);
        self.spans.push(span);
        self.code.len() - 1
    }

    fn here(&self) -> u32 {
        self.code.len() as u32
    }

    fn patch(&mut self, at: usize, target: u32) {
        match &mut self.code[at] {
            Instruction::Jump(t) | Instruction::JumpIfFalse(t) => *t = target,
            other => unreachable!("patching non-jump {:?}", other),
        }
    }

    fn temp(&mut self) -> u32 {
        let slot = self.locals.len() as u32;
        self.locals.push(format!("tmp{}", slot));
        slot
    }

    fn function(&mut self, info: &crate::sema::FunctionInfo, body: &Block) -> FunctionCode {
        let entry = self.here();
        self.locals = info.locals.iter().map(|l| l.name()).collect();
        self.block(body);
        if info.ret == Type::Void {
            self.emit(Instruction::Return, body.close);
        }
        FunctionCode {
            name: info.name.clone(),
            entry,
            arity: info.params.len() as u32,
            locals: std::mem::take(&mut self.locals),
        }
    }

    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.statement(stmt);
        }
    }

    fn statement(&mut self, stmt: &Stmt) {
        let span = stmt.span;
        match &stmt.kind {
            StmtKind::Decl {
                entity, ty, init, ..
            } => {
                match init {
                    Some(init) => self.expr(init),
                    None => {
                        self.emit(Instruction::Push(default_value(ty)), span);
                    }
                }
                self.emit(Instruction::Store(slot(entity)), span);
            }
            StmtKind::Assign { target, op, value } => self.assignment(target, *op, value, span),
            StmtKind::If {
                cond,
                then_block,
                else_block,
            } => {
                self.expr(cond);
                let to_else = self.emit(Instruction::JumpIfFalse(0), cond.span);
                self.block(then_block);
                match else_block {
                    Some(else_block) => {
                        let to_end = self.emit(Instruction::Jump(0), then_block.close);
                        let else_start = self.here();
                        self.patch(to_else, else_start);
                        self.block(else_block);
                        let end = self.here();
                        self.patch(to_end, end);
                    }
                    None => {
                        let end = self.here();
                        self.patch(to_else, end);
                    }
                }
            }
            StmtKind::While { cond, body } => {
                let start = self.here();
                self.expr(cond);
                let exit = self.emit(Instruction::JumpIfFalse(0), cond.span);
                self.loops.push(LoopCtx {
                    start,
                    breaks: Vec::new(),
                });
                self.block(body);
                self.emit(Instruction::Jump(start), body.close);
                let end = self.here();
                self.patch(exit, end);
                let ctx = self.loops.pop().expect("loop context");
                for at in ctx.breaks {
                    self.patch(at, end);
                }
            }
            StmtKind::Break => {
                let at = self.emit(Instruction::Jump(0), span);
                self.loops
                    .last_mut()
                    .expect("break inside loop")
                    .breaks
                    .push(at);
            }
            StmtKind::Continue => {
                let start = self.loops.last().expect("continue inside loop").start;
                self.emit(Instruction::Jump(start), span);
            }
            StmtKind::Return(value) => match value {
                Some(value) => {
                    self.expr(value);
                    self.emit(Instruction::ReturnValue, span);
                }
                None => {
                    self.emit(Instruction::Return, span);
                }
            },
            StmtKind::Describe { .. } => {}
            StmtKind::Expr(expr) => {
                self.expr(expr);
                if expr.ty != Type::Void {
                    self.emit(Instruction::Pop, span);
                }
            }
        }
    }

    fn assignment(&mut self, target: &LValue, op: Option<BinOp>, value: &Expr, span: Span) {
        let var = slot(&target.entity);
        let depth = target.indices.len() as u32;
        match (op, depth) {
            (None, 0) => {
                if !self.self_update(var, value, span) {
                    self.expr(value);
                }
                self.emit(Instruction::Store(var), span);
            }
            (Some(op), 0) => {
                // The old value is about to be replaced; move it out instead
                // of copying when the right side does not read it.
                let fetch = if mentions_slot(value, var) {
                    Instruction::Load(var)
                } else {
                    Instruction::Take(var)
                };
                self.emit(fetch, span);
                self.expr(value);
                self.emit(binary_instruction(op), span);
                self.emit(Instruction::Store(var), span);
            }
            (None, _) => {
                for index in &target.indices {
                    self.expr(index);
                }
                self.expr(value);
                self.emit(Instruction::SetIndex { slot: var, depth }, span);
            }
            (Some(op), _) => {
                // Evaluate each index once, keep it in a temporary, and use
                // it both to read the old element and to store the new one.
                let temps: Vec<u32> = target
                    .indices
                    .iter()
                    .map(|index| {
                        self.expr(index);
                        let t = self.temp();
                        self.emit(Instruction::Store(t), index.span);
                        t
                    })
                    .collect();
                for &t in &temps {
                    self.emit(Instruction::Load(t), span);
                }
                self.emit(Instruction::Load(var), span);
                for &t in &temps {
                    self.emit(Instruction::Load(t), span);
                    self.emit(Instruction::Index, span);
                }
                self.expr(value);
                self.emit(binary_instruction(op), span);
                self.emit(Instruction::SetIndex { slot: var, depth }, span);
            }
        }
    }

    /// `v = push(v, x)` and `v = v + x` where `x` does not read `v`: move
    /// `v` out instead of copying it. Returns false if `value` has another
    /// shape; then nothing was emitted.
    fn self_update(&mut self, var: u32, value: &Expr, span: Span) -> bool {
        let is_var = |e: &Expr| matches!(&e.kind, ExprKind::Entity(en) if en.slot == Some(var));
        let (rest, instruction) = match &value.kind {
            ExprKind::Builtin {
                builtin: Builtin::Push,
                args,
            } if args.len() == 2 && is_var(&args[0]) => (&args[1], Instruction::ArrayPush),
            ExprKind::Binary {
                op: BinOp::Add,
                left,
                right,
            } if is_var(left) => (right.as_ref(), Instruction::Add),
            _ => return false,
        };
        if mentions_slot(rest, var) {
            return false;
        }
        self.emit(Instruction::Take(var), span);
        self.expr(rest);
        self.emit(instruction, value.span);
        true
    }

    fn expr(&mut self, expr: &Expr) {
        let span = expr.span;
        match &expr.kind {
            ExprKind::Int(n) => {
                self.emit(Instruction::Push(Value::Int(*n)), span);
            }
            ExprKind::Str(s) => {
                self.emit(Instruction::Push(Value::Str(s.clone())), span);
            }
            ExprKind::Bool(b) => {
                self.emit(Instruction::Push(Value::Bool(*b)), span);
            }
            ExprKind::Entity(entity) => {
                self.emit(Instruction::Load(slot(entity)), span);
            }
            ExprKind::Array(items) => {
                for item in items {
                    self.expr(item);
                }
                self.emit(Instruction::MakeArray(items.len() as u32), span);
            }
            ExprKind::Index { target, index } => {
                self.expr(target);
                self.expr(index);
                self.emit(Instruction::Index, index.span);
            }
            ExprKind::Unary { op, operand } => {
                self.expr(operand);
                let instruction = match op {
                    UnaryOp::Neg => Instruction::Neg,
                    UnaryOp::Not => Instruction::Not,
                };
                self.emit(instruction, span);
            }
            ExprKind::Binary { op, left, right } => {
                self.expr(left);
                self.expr(right);
                self.emit(binary_instruction(*op), span);
            }
            ExprKind::Logical { op, left, right } => {
                // Short-circuit: the right side runs only when needed.
                self.expr(left);
                let to_short = self.emit(Instruction::JumpIfFalse(0), span);
                match op {
                    LogicOp::And => {
                        self.expr(right);
                        let to_end = self.emit(Instruction::Jump(0), span);
                        let short = self.here();
                        self.patch(to_short, short);
                        self.emit(Instruction::Push(Value::Bool(false)), span);
                        let end = self.here();
                        self.patch(to_end, end);
                    }
                    LogicOp::Or => {
                        self.emit(Instruction::Push(Value::Bool(true)), span);
                        let to_end = self.emit(Instruction::Jump(0), span);
                        let short = self.here();
                        self.patch(to_short, short);
                        self.expr(right);
                        let end = self.here();
                        self.patch(to_end, end);
                    }
                }
            }
            ExprKind::Call { callee, args } => {
                for arg in args {
                    self.expr(arg);
                }
                self.emit(Instruction::Call(slot(callee)), span);
            }
            ExprKind::Builtin { builtin, args } => {
                for arg in args {
                    self.expr(arg);
                }
                let instruction = match builtin {
                    Builtin::Print => Instruction::Print,
                    Builtin::Read => Instruction::Read,
                    Builtin::Len => Instruction::Len,
                    Builtin::Push => Instruction::ArrayPush,
                    Builtin::ToInt => Instruction::ToInt,
                    Builtin::ToStr => Instruction::ToStr,
                };
                self.emit(instruction, span);
            }
        }
    }
}

fn slot(entity: &Entity) -> u32 {
    entity.slot.unwrap_or_else(|| {
        panic!(
            "{} {} reached codegen without a slot",
            match entity.kind {
                EntityKind::Function => "function",
                _ => "entity",
            },
            entity.name()
        )
    })
}

/// True if `expr` reads the local in `slot`.
fn mentions_slot(expr: &Expr, slot: u32) -> bool {
    let any = |items: &[Expr]| items.iter().any(|e| mentions_slot(e, slot));
    match &expr.kind {
        ExprKind::Int(_) | ExprKind::Str(_) | ExprKind::Bool(_) => false,
        ExprKind::Entity(e) => e.slot == Some(slot),
        ExprKind::Array(items) => any(items),
        ExprKind::Index { target, index } => {
            mentions_slot(target, slot) || mentions_slot(index, slot)
        }
        ExprKind::Unary { operand, .. } => mentions_slot(operand, slot),
        ExprKind::Binary { left, right, .. } | ExprKind::Logical { left, right, .. } => {
            mentions_slot(left, slot) || mentions_slot(right, slot)
        }
        ExprKind::Call { args, .. } | ExprKind::Builtin { args, .. } => any(args),
    }
}

fn binary_instruction(op: BinOp) -> Instruction {
    match op {
        BinOp::Add => Instruction::Add,
        BinOp::Sub => Instruction::Sub,
        BinOp::Mul => Instruction::Mul,
        BinOp::Div => Instruction::Div,
        BinOp::Mod => Instruction::Mod,
        BinOp::Eq => Instruction::Eq,
        BinOp::Ne => Instruction::Ne,
        BinOp::Lt => Instruction::Lt,
        BinOp::Gt => Instruction::Gt,
        BinOp::Le => Instruction::Le,
        BinOp::Ge => Instruction::Ge,
    }
}

/// Value of a declared but uninitialized variable.
pub fn default_value(ty: &Type) -> Value {
    match ty {
        Type::Int | Type::Unknown | Type::Void => Value::Int(0),
        Type::Str => Value::Str(String::new()),
        Type::Bool => Value::Bool(false),
        Type::Array(_) => Value::array(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(source: &str) -> Program {
        crate::compile(source).expect("compiles")
    }

    #[test]
    fn functions_get_separate_slot_tables() {
        let p = compile(
            "fn f$0(v$5 int) -> int { int v$1 = v$5; ret v$1; } main { int v$0 = f$0(2); }",
        );
        assert_eq!(p.functions[0].locals, vec!["v$5", "v$1"]);
        assert_eq!(p.functions[0].arity, 1);
        assert_eq!(p.functions[1].name, "main");
        assert_eq!(p.main, 1);
        assert!(p.validate().is_ok());
    }

    #[test]
    fn short_circuit_and_uses_jumps() {
        let p = compile("main { bool v$0 = false && true; }");
        let main = &p.functions[p.main as usize];
        let code = &p.code[main.entry as usize..];
        assert!(matches!(code[1], Instruction::JumpIfFalse(_)));
        assert!(code.contains(&Instruction::Push(Value::Bool(false))));
    }

    #[test]
    fn uninitialized_declarations_store_defaults() {
        let p = compile("main { str v$0; int[] v$1; }");
        assert!(p
            .code
            .contains(&Instruction::Push(Value::Str(String::new()))));
        assert!(p.code.contains(&Instruction::Push(Value::array(vec![]))));
    }

    #[test]
    fn compound_index_assignment_uses_temporaries() {
        let p = compile("main { int[] v$0 = [1]; v$0[0] += 2; }");
        assert_eq!(p.functions[0].locals, vec!["v$0", "tmp1"]);
        assert!(p
            .code
            .contains(&Instruction::SetIndex { slot: 0, depth: 1 }));
    }

    #[test]
    fn self_updates_move_instead_of_copy() {
        let p = compile("main { int[] v$0 = []; v$0 = push(v$0, 1); str v$1 = \"\"; v$1 += \"a\"; v$1 = v$1 + v$1; }");
        let takes = p
            .code
            .iter()
            .filter(|i| matches!(i, Instruction::Take(_)))
            .count();
        assert_eq!(takes, 2, "{}", p.disassemble());
        assert_eq!(
            crate::run_source("main { str v$0 = \"ab\"; v$0 = v$0 + v$0; v$0 += v$0; print(v$0); int[] v$1 = [1]; v$1 = push(v$1, len(v$1)); print(v$1); }", "").unwrap(),
            "abababab\n[1, 1]\n"
        );
    }

    #[test]
    fn value_returning_calls_in_statements_are_popped() {
        let p = compile("fn f$0() -> int { ret 1; } fn f$1() { } main { f$0(); f$1(); }");
        let main = &p.functions[p.main as usize];
        let code = &p.code[main.entry as usize..];
        assert_eq!(
            code,
            &[
                Instruction::Call(0),
                Instruction::Pop,
                Instruction::Call(1),
                Instruction::Return
            ]
        );
    }
}
