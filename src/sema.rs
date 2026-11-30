//! Semantic analysis: name resolution and type checking.
//!
//! Runs after parsing and before code generation. It
//!
//! - resolves every `v$N`/`c$N` to a local slot of the enclosing function and
//!   every `f$N` to a function index (stored in [`Entity::slot`]);
//! - gives each function its own numbering, so `v$0` in two functions are two
//!   different variables;
//! - opens a new scope for every `if`, `else` and `while` body;
//! - checks types, arity, return values, `break`/`continue` placement and
//!   assignments to constants;
//! - collects per-entity information ([`ProgramInfo`]) for the tools
//!   (`info`, `doc`, `lint`, `renumber`) and the REPL.
//!
//! All errors are collected; analysis continues after an error, using
//! [`Type::Unknown`] to avoid follow-up errors.

use crate::{
    diagnostics::Diagnostic,
    parser::ast::*,
    span::Span,
    types::{EntityKind, Type},
};
use std::collections::HashMap;

/// Information about the analysed program.
#[derive(Debug, Clone)]
pub struct ProgramInfo {
    /// Functions in source order, followed by `main`.
    pub functions: Vec<FunctionInfo>,
    /// Index of `main` in `functions`.
    pub main: usize,
}

impl ProgramInfo {
    pub fn main_info(&self) -> &FunctionInfo {
        &self.functions[self.main]
    }
}

#[derive(Debug, Clone)]
pub struct FunctionInfo {
    /// `f$N` or `main`.
    pub name: String,
    /// The `N` of `f$N`; `None` for main.
    pub number: Option<u32>,
    pub params: Vec<Type>,
    pub ret: Type,
    pub doc: Option<String>,
    /// Span of the whole function.
    pub span: Span,
    /// Span of the `f$N` (or `main`) in the header.
    pub name_span: Span,
    /// Parameters first, then declarations in source order. Index = slot.
    pub locals: Vec<LocalInfo>,
    /// Number of call sites outside the function itself.
    pub external_calls: u32,
    /// Every occurrence of `f$N` (header, calls, describe).
    pub refs: Vec<Span>,
}

#[derive(Debug, Clone)]
pub struct LocalInfo {
    pub kind: EntityKind,
    pub number: u32,
    pub ty: Type,
    pub doc: Option<String>,
    /// Span of the entity in its declaration.
    pub span: Span,
    pub slot: u32,
    pub is_param: bool,
    /// Number of reads (assignments do not count, compound ones do).
    pub reads: u32,
    /// Scope depth: 0 for parameters and the function's top level.
    pub depth: usize,
    /// Every occurrence: declaration, reads, writes, describe.
    pub refs: Vec<Span>,
}

impl LocalInfo {
    pub fn name(&self) -> String {
        self.kind.name(self.number)
    }
}

/// An entity that exists in `main` before analysis starts (REPL sessions).
#[derive(Debug, Clone)]
pub struct Preset {
    pub kind: EntityKind,
    pub number: u32,
    pub ty: Type,
    pub doc: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Entities declared at the top of `main`, in slot order.
    pub main_presets: Vec<Preset>,
}

pub fn analyze(program: &mut Program) -> Result<ProgramInfo, Vec<Diagnostic>> {
    analyze_with(program, &Options::default())
}

pub fn analyze_with(
    program: &mut Program,
    options: &Options,
) -> Result<ProgramInfo, Vec<Diagnostic>> {
    let mut analyzer = Analyzer {
        errors: Vec::new(),
        functions: Vec::new(),
        by_number: HashMap::new(),
        ctx: None,
    };
    let info = analyzer.program(program, options);
    if analyzer.errors.is_empty() {
        Ok(info)
    } else {
        analyzer.errors.sort_by_key(|d| d.span.start);
        Err(analyzer.errors)
    }
}

struct Analyzer {
    errors: Vec<Diagnostic>,
    functions: Vec<FunctionInfo>,
    by_number: HashMap<u32, usize>,
    ctx: Option<FnCtx>,
}

/// State for the function being analysed.
struct FnCtx {
    index: usize,
    locals: Vec<LocalInfo>,
    /// Each scope maps (kind, number) to a local index.
    scopes: Vec<HashMap<(EntityKind, u32), usize>>,
    ret: Type,
    is_main: bool,
    loop_depth: usize,
}

impl Analyzer {
    fn error(&mut self, diagnostic: Diagnostic) {
        self.errors.push(diagnostic);
    }

    fn ctx(&mut self) -> &mut FnCtx {
        self.ctx.as_mut().expect("inside a function")
    }

    // ---- program and functions ----

    fn program(&mut self, program: &mut Program, options: &Options) -> ProgramInfo {
        // Pass 1: function signatures, so calls can appear before definitions.
        for item in &program.items {
            if let Item::Function(f) = item {
                let number = f.name.number;
                if let Some(&previous) = self.by_number.get(&number) {
                    let prev_span = self.functions[previous].name_span;
                    self.error(
                        Diagnostic::error(
                            format!("function f${} is already defined at {}", number, prev_span),
                            f.name.span,
                        )
                        .with_help("give each function its own number"),
                    );
                    continue;
                }
                self.by_number.insert(number, self.functions.len());
                self.functions.push(FunctionInfo {
                    name: f.name.name(),
                    number: Some(number),
                    params: f.params.iter().map(|p| p.ty.clone()).collect(),
                    ret: f.ret.clone().unwrap_or(Type::Void),
                    doc: f.doc.clone(),
                    span: f.span,
                    name_span: f.name.span,
                    locals: Vec::new(),
                    external_calls: 0,
                    refs: vec![f.name.span],
                });
            }
        }

        let mains: Vec<Span> = program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Main(m) => Some(m.span),
                _ => None,
            })
            .collect();
        let main_index = self.functions.len();
        let main_span = mains.first().copied().unwrap_or_default();
        if mains.is_empty() {
            self.error(
                Diagnostic::error("program has no main block", Span::default())
                    .with_help("add 'main { ... }' as the entry point"),
            );
        }
        for extra in mains.iter().skip(1) {
            let span = Span::new(extra.start, extra.start + 4, extra.line, extra.column);
            self.error(Diagnostic::error(
                format!(
                    "a program has only one main block; the first is at {}",
                    main_span
                ),
                span,
            ));
        }
        self.functions.push(FunctionInfo {
            name: "main".to_string(),
            number: None,
            params: Vec::new(),
            ret: Type::Void,
            doc: None,
            span: main_span,
            name_span: Span::new(
                main_span.start,
                main_span.start + 4,
                main_span.line,
                main_span.column,
            ),
            locals: Vec::new(),
            external_calls: 0,
            refs: Vec::new(),
        });

        // Pass 2: bodies.
        let mut seen_main = false;
        for item in &mut program.items {
            match item {
                Item::Function(f) => {
                    let Some(&index) = self.by_number.get(&f.name.number) else {
                        continue;
                    };
                    if self.functions[index].name_span != f.name.span {
                        continue; // duplicate definition, already reported
                    }
                    f.name.slot = Some(index as u32);
                    self.function(f, index);
                }
                Item::Main(m) => {
                    if seen_main {
                        continue;
                    }
                    seen_main = true;
                    self.functions[main_index].doc = m.doc.clone();
                    self.main(m, main_index, &options.main_presets);
                }
            }
        }

        ProgramInfo {
            functions: std::mem::take(&mut self.functions),
            main: main_index,
        }
    }

    fn function(&mut self, f: &mut Function, index: usize) {
        let ret = self.functions[index].ret.clone();
        self.ctx = Some(FnCtx {
            index,
            locals: Vec::new(),
            scopes: vec![HashMap::new()],
            ret: ret.clone(),
            is_main: false,
            loop_depth: 0,
        });
        for param in &mut f.params {
            let slot = self.declare(&param.entity, param.ty.clone(), None, true);
            param.entity.slot = slot;
        }
        self.statements(&mut f.body.stmts);

        if ret != Type::Void && !always_returns(&f.body.stmts) {
            let name = f.name.name();
            self.error(
                Diagnostic::error(
                    format!(
                        "{} can reach the end without returning {}",
                        name,
                        with_article(&ret)
                    ),
                    f.body.close,
                )
                .with_help("add a 'ret' statement on every path"),
            );
        }
        self.finish_function(index);
    }

    fn main(&mut self, m: &mut MainBlock, index: usize, presets: &[Preset]) {
        self.ctx = Some(FnCtx {
            index,
            locals: Vec::new(),
            scopes: vec![HashMap::new()],
            ret: Type::Void,
            is_main: true,
            loop_depth: 0,
        });
        for preset in presets {
            let entity = Entity::new(preset.kind, preset.number, Span::default());
            self.declare(&entity, preset.ty.clone(), preset.doc.clone(), false);
            let ctx = self.ctx();
            if let Some(local) = ctx.locals.last_mut() {
                local.reads = 1;
                local.refs.clear();
            }
        }
        self.statements(&mut m.body.stmts);
        self.finish_function(index);
    }

    fn finish_function(&mut self, index: usize) {
        if let Some(ctx) = self.ctx.take() {
            self.functions[index].locals = ctx.locals;
        }
    }

    // ---- scopes ----

    fn push_scope(&mut self) {
        self.ctx().scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.ctx().scopes.pop();
    }

    fn lookup(&self, kind: EntityKind, number: u32) -> Option<usize> {
        let ctx = self.ctx.as_ref()?;
        ctx.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(&(kind, number)).copied())
    }

    /// Declare a local in the innermost scope. Returns its slot.
    fn declare(
        &mut self,
        entity: &Entity,
        ty: Type,
        doc: Option<String>,
        is_param: bool,
    ) -> Option<u32> {
        let key = (entity.kind, entity.number);
        if let Some(existing) = self.lookup(entity.kind, entity.number) {
            let ctx = self.ctx.as_ref().expect("inside a function");
            let previous = &ctx.locals[existing];
            let where_ = if previous.span.is_unknown() {
                "earlier in this session".to_string()
            } else {
                format!("at {}", previous.span)
            };
            let free = self.next_free_number(entity.kind);
            self.error(
                Diagnostic::error(
                    format!("{} is already declared {}", entity.name(), where_),
                    entity.span,
                )
                .with_help(format!(
                    "each number can be declared once per scope chain; {} is free",
                    entity.kind.name(free)
                )),
            );
            return None;
        }
        let ctx = self.ctx();
        let slot = ctx.locals.len() as u32;
        let depth = ctx.scopes.len() - 1;
        ctx.locals.push(LocalInfo {
            kind: entity.kind,
            number: entity.number,
            ty,
            doc,
            span: entity.span,
            slot,
            is_param,
            reads: 0,
            depth,
            refs: if entity.span.is_unknown() {
                Vec::new()
            } else {
                vec![entity.span]
            },
        });
        ctx.scopes
            .last_mut()
            .expect("scope")
            .insert(key, slot as usize);
        Some(slot)
    }

    fn next_free_number(&self, kind: EntityKind) -> u32 {
        let Some(ctx) = self.ctx.as_ref() else {
            return 0;
        };
        let used: Vec<u32> = ctx
            .locals
            .iter()
            .filter(|l| l.kind == kind)
            .map(|l| l.number)
            .collect();
        (0..).find(|n| !used.contains(n)).unwrap_or(0)
    }

    /// Resolve a variable or constant reference.
    fn resolve_local(&mut self, entity: &mut Entity, is_read: bool) -> Option<Type> {
        match self.lookup(entity.kind, entity.number) {
            Some(index) => {
                let ctx = self.ctx();
                let local = &mut ctx.locals[index];
                if is_read {
                    local.reads += 1;
                }
                local.refs.push(entity.span);
                entity.slot = Some(local.slot);
                Some(local.ty.clone())
            }
            None => {
                let name = entity.name();
                let help = match entity.kind {
                    EntityKind::Constant => {
                        format!("declare it first, for example 'int {} = 0;'", name)
                    }
                    _ => format!("declare it first, for example 'int {} = 0;'", name),
                };
                self.error(
                    Diagnostic::error(
                        format!("{} is not declared in this scope", name),
                        entity.span,
                    )
                    .with_help(help),
                );
                None
            }
        }
    }

    // ---- statements ----

    fn statements(&mut self, stmts: &mut [Stmt]) {
        for stmt in stmts {
            self.statement(stmt);
        }
    }

    fn scoped_block(&mut self, block: &mut Block) {
        self.push_scope();
        self.statements(&mut block.stmts);
        self.pop_scope();
    }

    fn statement(&mut self, stmt: &mut Stmt) {
        match &mut stmt.kind {
            StmtKind::Decl {
                entity,
                ty,
                init,
                doc,
            } => {
                if let Some(init) = init {
                    let actual = self.value_expr(init);
                    if !ty.accepts(&actual) {
                        self.error(type_mismatch(ty, &actual, init.span));
                    }
                }
                entity.slot = self.declare(entity, ty.clone(), doc.clone(), false);
            }
            StmtKind::Assign { target, op, value } => self.assignment(target, *op, value),
            StmtKind::If {
                cond,
                then_block,
                else_block,
            } => {
                self.condition(cond, "if");
                self.scoped_block(then_block);
                if let Some(else_block) = else_block {
                    self.scoped_block(else_block);
                }
            }
            StmtKind::While { cond, body } => {
                self.condition(cond, "while");
                self.ctx().loop_depth += 1;
                self.scoped_block(body);
                self.ctx().loop_depth -= 1;
            }
            StmtKind::Break | StmtKind::Continue => {
                if self.ctx().loop_depth == 0 {
                    let word = if matches!(stmt.kind, StmtKind::Break) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.error(Diagnostic::error(
                        format!("'{}' can only be used inside a while loop", word),
                        stmt.span,
                    ));
                }
            }
            StmtKind::Return(value) => self.return_statement(value, stmt.span),
            StmtKind::Describe { target, text } => self.describe(target, text),
            StmtKind::Expr(expr) => {
                self.expr(expr);
            }
        }
    }

    fn condition(&mut self, cond: &mut Expr, keyword: &str) {
        let ty = self.value_expr(cond);
        if !Type::Bool.accepts(&ty) {
            let mut d = Diagnostic::error(
                format!("{} condition must be bool, found {}", keyword, ty),
                cond.span,
            );
            if ty == Type::Int {
                d = d.with_help("compare explicitly, for example 'v$0 != 0'");
            }
            self.error(d);
        }
    }

    fn return_statement(&mut self, value: &mut Option<Expr>, span: Span) {
        let ctx = self.ctx();
        let ret = ctx.ret.clone();
        let is_main = ctx.is_main;
        let index = ctx.index;
        let fname = self.functions[index].name.clone();
        match value {
            Some(expr) => {
                let actual = self.value_expr(expr);
                if is_main {
                    self.error(
                        Diagnostic::error("main cannot return a value", expr.span)
                            .with_help("use 'ret;' to stop the program"),
                    );
                } else if ret == Type::Void {
                    self.error(
                        Diagnostic::error(
                            format!(
                                "{} has no return type, so 'ret' cannot return a value",
                                fname
                            ),
                            expr.span,
                        )
                        .with_help(format!(
                            "declare one in the header, for example '-> {}'",
                            actual
                        )),
                    );
                } else if !ret.accepts(&actual) {
                    self.error(type_mismatch(&ret, &actual, expr.span));
                }
            }
            None => {
                if ret != Type::Void {
                    self.error(Diagnostic::error(
                        format!("{} must return {}", fname, with_article(&ret)),
                        span,
                    ));
                }
            }
        }
    }

    fn describe(&mut self, target: &mut Entity, text: &str) {
        let append = |doc: &mut Option<String>| {
            *doc = Some(match doc.take() {
                Some(existing) => format!("{}\n{}", existing, text),
                None => text.to_string(),
            });
        };
        match target.kind {
            EntityKind::Function => match self.by_number.get(&target.number).copied() {
                Some(index) => {
                    target.slot = Some(index as u32);
                    let f = &mut self.functions[index];
                    f.refs.push(target.span);
                    append(&mut f.doc);
                }
                None => self.error(Diagnostic::error(
                    format!("describe: function {} is not defined", target.name()),
                    target.span,
                )),
            },
            _ => match self.lookup(target.kind, target.number) {
                Some(index) => {
                    let local = &mut self.ctx().locals[index];
                    local.refs.push(target.span);
                    target.slot = Some(local.slot);
                    append(&mut local.doc);
                }
                None => self.error(
                    Diagnostic::error(
                        format!("describe: {} is not declared in this scope", target.name()),
                        target.span,
                    )
                    .with_help("describe an entity after its declaration"),
                ),
            },
        }
    }

    fn assignment(&mut self, target: &mut LValue, op: Option<BinOp>, value: &mut Expr) {
        let value_ty = self.value_expr(value);
        for index in &mut target.indices {
            self.index_expr(index);
        }
        if target.entity.kind == EntityKind::Constant {
            let name = target.entity.name();
            if self.resolve_local(&mut target.entity, false).is_none() {
                return; // "not declared" already reported
            }
            self.error(
                Diagnostic::error(
                    format!("cannot assign to constant {}", name),
                    target.entity.span,
                )
                .with_help("constants (c$N) never change; declare a variable (v$N) instead"),
            );
            return;
        }
        let Some(mut ty) = self.resolve_local(&mut target.entity, op.is_some()) else {
            return;
        };
        for index in &target.indices {
            ty = match ty {
                Type::Array(elem) => *elem,
                Type::Unknown => Type::Unknown,
                Type::Str => {
                    self.error(
                        Diagnostic::error("strings cannot be changed in place", index.span)
                            .with_help("build a new string with + and assign it"),
                    );
                    return;
                }
                other => {
                    self.error(Diagnostic::error(
                        format!("cannot index into a value of type {}", other),
                        index.span,
                    ));
                    return;
                }
            };
        }
        let result = match op {
            None => value_ty,
            Some(op) => match self.binary_type(op, &ty, &value_ty, value.span) {
                Some(t) => t,
                None => return,
            },
        };
        if !ty.accepts(&result) {
            self.error(type_mismatch(&ty, &result, value.span));
        }
    }

    // ---- expressions ----

    /// Check an expression that must produce a value.
    fn value_expr(&mut self, expr: &mut Expr) -> Type {
        let ty = self.expr(expr);
        if ty == Type::Void {
            let message = match &expr.kind {
                ExprKind::Call { callee, .. } => {
                    format!("{} does not return a value", callee.name())
                }
                ExprKind::Builtin { builtin, .. } => {
                    format!("{}(...) does not return a value", builtin.name())
                }
                _ => "this expression has no value".to_string(),
            };
            self.error(Diagnostic::error(message, expr.span));
            expr.ty = Type::Unknown;
            return Type::Unknown;
        }
        ty
    }

    fn index_expr(&mut self, index: &mut Expr) {
        let ty = self.value_expr(index);
        if !Type::Int.accepts(&ty) {
            self.error(Diagnostic::error(
                format!("index must be int, found {}", ty),
                index.span,
            ));
        }
    }

    fn expr(&mut self, expr: &mut Expr) -> Type {
        let span = expr.span;
        let ty = match &mut expr.kind {
            ExprKind::Int(_) => Type::Int,
            ExprKind::Str(_) => Type::Str,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Entity(entity) => self.resolve_local(entity, true).unwrap_or(Type::Unknown),
            ExprKind::Array(items) => {
                let mut elem = Type::Unknown;
                for item in items.iter_mut() {
                    let ty = self.value_expr(item);
                    if elem.accepts(&ty) {
                        elem = elem.unify(&ty);
                    } else {
                        self.error(Diagnostic::error(
                            format!(
                                "array elements must all have the same type: expected {}, found {}",
                                elem, ty
                            ),
                            item.span,
                        ));
                    }
                }
                Type::array_of(elem)
            }
            ExprKind::Index { target, index } => {
                let target_ty = self.value_expr(target);
                self.index_expr(index);
                match target_ty {
                    Type::Array(elem) => *elem,
                    Type::Str => Type::Str,
                    Type::Unknown => Type::Unknown,
                    other => {
                        self.error(Diagnostic::error(
                            format!("cannot index into a value of type {}", other),
                            target.span,
                        ));
                        Type::Unknown
                    }
                }
            }
            ExprKind::Unary { op, operand } => {
                let ty = self.value_expr(operand);
                let (expected, name) = match op {
                    UnaryOp::Neg => (Type::Int, "-"),
                    UnaryOp::Not => (Type::Bool, "!"),
                };
                if !expected.accepts(&ty) {
                    self.error(Diagnostic::error(
                        format!("unary '{}' needs {}, found {}", name, expected, ty),
                        operand.span,
                    ));
                }
                expected
            }
            ExprKind::Binary { op, left, right } => {
                let lt = self.value_expr(left);
                let rt = self.value_expr(right);
                self.binary_type(*op, &lt, &rt, span)
                    .unwrap_or(Type::Unknown)
            }
            ExprKind::Logical { op, left, right } => {
                let name = match op {
                    LogicOp::And => "&&",
                    LogicOp::Or => "||",
                };
                for side in [left, right] {
                    let ty = self.value_expr(side);
                    if !Type::Bool.accepts(&ty) {
                        self.error(Diagnostic::error(
                            format!("'{}' needs bool operands, found {}", name, ty),
                            side.span,
                        ));
                    }
                }
                Type::Bool
            }
            ExprKind::Call { callee, args } => self.call(callee, args, span),
            ExprKind::Builtin { builtin, args } => self.builtin(*builtin, args, span),
        };
        expr.ty = ty.clone();
        ty
    }

    /// Result type of `left op right`, or `None` after reporting an error.
    fn binary_type(&mut self, op: BinOp, left: &Type, right: &Type, span: Span) -> Option<Type> {
        use Type::*;
        let symbol = op.symbol();
        let result = match op {
            BinOp::Add => match (left, right) {
                (Unknown, t) | (t, Unknown) if !matches!(t, Bool | Void) => Some(t.clone()),
                (Int, Int) => Some(Int),
                (Str, Str) => Some(Str),
                (Array(_), Array(_)) if left.accepts(right) => Some(left.unify(right)),
                _ => None,
            },
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => match (left, right) {
                (Int | Unknown, Int | Unknown) => Some(Int),
                _ => None,
            },
            BinOp::Eq | BinOp::Ne => left.accepts(right).then_some(Bool),
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => match (left, right) {
                (Int | Unknown, Int | Unknown) | (Str | Unknown, Str | Unknown) => Some(Bool),
                _ => None,
            },
        };
        if result.is_none() {
            let mut d = match op {
                BinOp::Eq | BinOp::Ne => {
                    Diagnostic::error(format!("cannot compare {} with {}", left, right), span)
                }
                _ => Diagnostic::error(
                    format!(
                        "operator '{}' cannot be applied to {} and {}",
                        symbol, left, right
                    ),
                    span,
                ),
            };
            if op == BinOp::Add && (*left == Str || *right == Str) {
                d = d.with_help("convert the other side with str(...) first");
            }
            self.error(d);
        }
        result
    }

    fn call(&mut self, callee: &mut Entity, args: &mut [Expr], span: Span) -> Type {
        let arg_types: Vec<Type> = args.iter_mut().map(|a| self.value_expr(a)).collect();
        let Some(index) = self.by_number.get(&callee.number).copied() else {
            self.error(
                Diagnostic::error(
                    format!("function {} is not defined", callee.name()),
                    callee.span,
                )
                .with_help("define it with 'fn' at the top level"),
            );
            return Type::Unknown;
        };
        callee.slot = Some(index as u32);
        let current = self.ctx.as_ref().map(|c| c.index);
        let f = &mut self.functions[index];
        f.refs.push(callee.span);
        if current != Some(index) {
            f.external_calls += 1;
        }
        let params = f.params.clone();
        let ret = f.ret.clone();
        let name = f.name.clone();
        if params.len() != arg_types.len() {
            self.error(Diagnostic::error(
                format!(
                    "{} takes {} argument{}, but {} {} given",
                    name,
                    params.len(),
                    plural(params.len()),
                    arg_types.len(),
                    if arg_types.len() == 1 { "was" } else { "were" }
                ),
                span,
            ));
        } else {
            for (i, (param, arg)) in params.iter().zip(&arg_types).enumerate() {
                if !param.accepts(arg) {
                    self.error(Diagnostic::error(
                        format!(
                            "argument {} of {} must be {}, found {}",
                            i + 1,
                            name,
                            param,
                            arg
                        ),
                        args[i].span,
                    ));
                }
            }
        }
        ret
    }

    fn builtin(&mut self, builtin: Builtin, args: &mut [Expr], span: Span) -> Type {
        let expected = match builtin {
            Builtin::Read => 0,
            Builtin::Push => 2,
            _ => 1,
        };
        let types: Vec<Type> = args.iter_mut().map(|a| self.value_expr(a)).collect();
        if types.len() != expected {
            self.error(Diagnostic::error(
                format!(
                    "{}(...) takes {} argument{}, but {} {} given",
                    builtin.name(),
                    expected,
                    plural(expected),
                    types.len(),
                    if types.len() == 1 { "was" } else { "were" }
                ),
                span,
            ));
            return match builtin {
                Builtin::Print => Type::Void,
                Builtin::Read | Builtin::ToStr => Type::Str,
                Builtin::Len | Builtin::ToInt => Type::Int,
                Builtin::Push => Type::Unknown,
            };
        }
        match builtin {
            Builtin::Print => Type::Void,
            Builtin::Read => Type::Str,
            Builtin::ToStr => Type::Str,
            Builtin::Len => {
                if !matches!(types[0], Type::Str | Type::Array(_) | Type::Unknown) {
                    self.error(Diagnostic::error(
                        format!("len(...) needs a str or an array, found {}", types[0]),
                        args[0].span,
                    ));
                }
                Type::Int
            }
            Builtin::ToInt => {
                if !matches!(types[0], Type::Int | Type::Str | Type::Bool | Type::Unknown) {
                    self.error(Diagnostic::error(
                        format!("int(...) converts str, int or bool, found {}", types[0]),
                        args[0].span,
                    ));
                }
                Type::Int
            }
            Builtin::Push => match &types[0] {
                Type::Array(elem) => {
                    if elem.accepts(&types[1]) {
                        Type::array_of(elem.unify(&types[1]))
                    } else {
                        self.error(Diagnostic::error(
                            format!("cannot push {} onto {}", types[1], types[0]),
                            args[1].span,
                        ));
                        types[0].clone()
                    }
                }
                Type::Unknown => Type::Unknown,
                other => {
                    self.error(Diagnostic::error(
                        format!(
                            "push(...) needs an array as its first argument, found {}",
                            other
                        ),
                        args[0].span,
                    ));
                    Type::Unknown
                }
            },
        }
    }
}

/// `an int`, `a str`, `an int[]`.
fn with_article(ty: &Type) -> String {
    let text = ty.to_string();
    let article = if text.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{} {}", article, text)
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

fn type_mismatch(expected: &Type, actual: &Type, span: Span) -> Diagnostic {
    let d = Diagnostic::error(
        format!("type mismatch: expected {}, found {}", expected, actual),
        span,
    );
    match (expected, actual) {
        (Type::Int, Type::Str) => d.with_help("convert with int(...)"),
        (Type::Str, _) if *actual != Type::Void => d.with_help("convert with str(...)"),
        _ => d,
    }
}

/// True if executing `stmts` always ends in `ret` (or never finishes).
pub fn always_returns(stmts: &[Stmt]) -> bool {
    stmts.iter().any(stmt_always_returns)
}

fn stmt_always_returns(stmt: &Stmt) -> bool {
    match &stmt.kind {
        StmtKind::Return(_) => true,
        StmtKind::If {
            then_block,
            else_block: Some(else_block),
            ..
        } => always_returns(&then_block.stmts) && always_returns(&else_block.stmts),
        StmtKind::While { cond, body } => {
            matches!(cond.kind, ExprKind::Bool(true)) && !contains_break(&body.stmts)
        }
        _ => false,
    }
}

/// True if `stmts` contain a `break` that targets the enclosing loop.
fn contains_break(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match &stmt.kind {
        StmtKind::Break => true,
        StmtKind::If {
            then_block,
            else_block,
            ..
        } => {
            contains_break(&then_block.stmts)
                || else_block
                    .as_ref()
                    .is_some_and(|b| contains_break(&b.stmts))
        }
        // A nested loop's breaks belong to that loop.
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn check(source: &str) -> Result<ProgramInfo, Vec<String>> {
        let (mut program, errors) = parse(source);
        assert!(errors.is_empty(), "parse errors: {:?}", errors);
        analyze(&mut program).map_err(|ds| ds.into_iter().map(|d| d.message).collect())
    }

    fn errors(source: &str) -> Vec<String> {
        check(source).err().unwrap_or_default()
    }

    fn ok(source: &str) -> ProgramInfo {
        match check(source) {
            Ok(info) => info,
            Err(e) => panic!("unexpected errors: {:#?}", e),
        }
    }

    #[test]
    fn numbers_are_local_to_each_function() {
        let info = ok("fn f$0(v$0 int) -> int { int v$1 = v$0; ret v$1; }\n\
                       fn f$1(v$5 int) -> int { ret v$5; }\n\
                       main { int v$0 = f$1(f$0(1)); print(v$0); }");
        assert_eq!(info.functions.len(), 3);
        assert_eq!(info.main, 2);
        let f1 = &info.functions[1];
        assert_eq!(f1.locals[0].name(), "v$5");
        assert_eq!(f1.locals[0].slot, 0);
        assert!(f1.locals[0].is_param);
        assert_eq!(info.functions[0].locals.len(), 2);
        assert_eq!(info.main_info().locals.len(), 1);
    }

    #[test]
    fn functions_can_be_called_before_their_definition_and_recursively() {
        ok("main { print(f$1(3)); }\nfn f$1(v$0 int) -> int { if (v$0 <= 0) { ret 0; } ret f$1(v$0 - 1); }");
    }

    #[test]
    fn blocks_open_scopes_and_siblings_may_reuse_numbers() {
        let info =
            ok("main { if (true) { int v$1 = 1; print(v$1); } else { int v$1 = 2; print(v$1); } }");
        let locals = &info.main_info().locals;
        assert_eq!(locals.len(), 2);
        assert_eq!(locals[0].depth, 1);
        assert_eq!(
            errors("main { if (true) { int v$1 = 1; } print(v$1); }"),
            vec!["v$1 is not declared in this scope"]
        );
        assert_eq!(
            errors("main { int v$1 = 1; while (false) { int v$1 = 2; } }"),
            vec!["v$1 is already declared at 1:12"]
        );
        assert_eq!(
            errors("fn f$0(v$0 int) { int v$0 = 1; } main { }"),
            vec!["v$0 is already declared at 1:8"]
        );
    }

    #[test]
    fn checks_declaration_and_assignment_types() {
        assert_eq!(
            errors("main { int v$0 = true; }"),
            vec!["type mismatch: expected int, found bool"]
        );
        assert_eq!(
            errors("main { str v$0 = \"a\"; v$0 = 1; }"),
            vec!["type mismatch: expected str, found int"]
        );
        assert_eq!(
            errors("main { int c$0 = 1; c$0 = 2; }"),
            vec!["cannot assign to constant c$0"]
        );
        assert_eq!(
            errors("main { int v$0 = 1; v$0 += \"x\"; }"),
            vec!["operator '+' cannot be applied to int and str"]
        );
        ok("main { str v$0 = \"a\"; v$0 += \"b\"; int[] v$1 = []; v$1 += [1]; v$1[0] *= 2; }");
    }

    #[test]
    fn checks_operators() {
        assert_eq!(
            errors("main { bool v$0 = 1 < \"a\"; }"),
            vec!["operator '<' cannot be applied to int and str"]
        );
        assert_eq!(
            errors("main { bool v$0 = 1 == true; }"),
            vec!["cannot compare int with bool"]
        );
        assert_eq!(
            errors("main { bool v$0 = 1 && true; }"),
            vec!["'&&' needs bool operands, found int"]
        );
        assert_eq!(
            errors("main { int v$0 = -true; }"),
            vec!["unary '-' needs int, found bool"]
        );
        assert_eq!(
            errors("main { if (1) { } }"),
            vec!["if condition must be bool, found int"]
        );
        ok("main { bool v$0 = \"a\" < \"b\" && [1] == [1] && !false; }");
    }

    #[test]
    fn checks_arrays_and_indexing() {
        assert_eq!(
            errors("main { int[] v$0 = [1, \"a\"]; }"),
            vec!["array elements must all have the same type: expected int, found str"]
        );
        assert_eq!(
            errors("main { int v$0 = 1; print(v$0[0]); }"),
            vec!["cannot index into a value of type int"]
        );
        assert_eq!(
            errors("main { int[] v$0 = [1]; print(v$0[true]); }"),
            vec!["index must be int, found bool"]
        );
        assert_eq!(
            errors("main { str v$0 = \"ab\"; v$0[0] = \"x\"; }"),
            vec!["strings cannot be changed in place"]
        );
        ok("main { int[][] v$0 = [[1], []]; int v$1 = v$0[0][0]; str v$2 = \"ab\"[1]; }");
    }

    #[test]
    fn checks_calls_and_returns() {
        assert_eq!(
            errors("fn f$0(v$0 int) -> int { ret v$0; } main { print(f$0()); }"),
            vec!["f$0 takes 1 argument, but 0 were given"]
        );
        assert_eq!(
            errors("fn f$0(v$0 int) -> int { ret v$0; } main { print(f$0(\"a\")); }"),
            vec!["argument 1 of f$0 must be int, found str"]
        );
        assert_eq!(
            errors("main { print(f$3()); }"),
            vec!["function f$3 is not defined"]
        );
        assert_eq!(
            errors("fn f$0() { } main { int v$0 = f$0(); }"),
            vec!["f$0 does not return a value"]
        );
        assert_eq!(
            errors("fn f$0() -> int { ret \"a\"; } main { }"),
            vec!["type mismatch: expected int, found str"]
        );
        assert_eq!(
            errors("fn f$0() -> int { ret; } main { }"),
            vec!["f$0 must return an int"]
        );
        assert_eq!(
            errors("fn f$0() { ret 1; } main { }"),
            vec!["f$0 has no return type, so 'ret' cannot return a value"]
        );
        assert_eq!(
            errors("main { ret 1; }"),
            vec!["main cannot return a value"]
        );
    }

    #[test]
    fn detects_missing_returns() {
        assert_eq!(
            errors("fn f$0(v$0 int) -> int { if (v$0 > 0) { ret 1; } } main { }"),
            vec!["f$0 can reach the end without returning an int"]
        );
        ok("fn f$0(v$0 int) -> int { if (v$0 > 0) { ret 1; } else { ret 2; } } main { }");
        ok("fn f$0() -> int { while (true) { } } main { }");
        assert_eq!(
            errors("fn f$0() -> int { while (true) { break; } } main { }"),
            vec!["f$0 can reach the end without returning an int"]
        );
    }

    #[test]
    fn checks_builtins() {
        assert_eq!(
            errors("main { print(1, 2); }"),
            vec!["print(...) takes 1 argument, but 2 were given"]
        );
        assert_eq!(
            errors("main { int v$0 = print(1); }"),
            vec!["print(...) does not return a value"]
        );
        assert_eq!(
            errors("main { print(len(5)); }"),
            vec!["len(...) needs a str or an array, found int"]
        );
        assert_eq!(
            errors("main { int[] v$0 = push([1], \"a\"); }"),
            vec!["cannot push str onto int[]"]
        );
        assert_eq!(
            errors("main { print(int([1])); }"),
            vec!["int(...) converts str, int or bool, found int[]"]
        );
        ok("main { int[] v$0 = push([], 1); str v$1 = read(); int v$2 = int(v$1) + len(v$0); print(str(v$0)); }");
    }

    #[test]
    fn checks_loops_and_program_structure() {
        assert_eq!(
            errors("main { break; }"),
            vec!["'break' can only be used inside a while loop"]
        );
        assert_eq!(errors("fn f$0() { }"), vec!["program has no main block"]);
        assert_eq!(
            errors("main { } main { }"),
            vec!["a program has only one main block; the first is at 1:1"]
        );
        assert_eq!(
            errors("fn f$0() { } fn f$0() { } main { }"),
            vec!["function f$0 is already defined at 1:4"]
        );
    }

    #[test]
    fn describe_requires_a_declared_target_and_extends_docs() {
        let info = ok("/// Adds\nfn f$0() { } main { /// counter\n int v$0 = 1; describe(v$0, \"more\"); describe(f$0, \"x\"); }");
        assert_eq!(info.functions[0].doc.as_deref(), Some("Adds\nx"));
        assert_eq!(
            info.main_info().locals[0].doc.as_deref(),
            Some("counter\nmore")
        );
        assert_eq!(
            errors("main { describe(v$4, \"x\"); }"),
            vec!["describe: v$4 is not declared in this scope"]
        );
    }

    #[test]
    fn reports_every_error_not_only_the_first() {
        let errs = errors("main { int v$0 = true; print(v$9); bool v$1 = 1; }");
        assert_eq!(errs.len(), 3, "{:?}", errs);
    }

    #[test]
    fn tracks_reads_and_references() {
        let info = ok("main { int v$0 = 1; int v$1 = 2; v$1 = v$0; v$1 += 1; }");
        let locals = &info.main_info().locals;
        assert_eq!(locals[0].reads, 1);
        assert_eq!(locals[1].reads, 1);
        assert_eq!(locals[1].refs.len(), 3);
    }

    #[test]
    fn presets_are_visible_in_main() {
        let (mut program, _) = parse("main { v$3 = v$3 + 1; }");
        let options = Options {
            main_presets: vec![Preset {
                kind: EntityKind::Variable,
                number: 3,
                ty: Type::Int,
                doc: None,
            }],
        };
        let info = analyze_with(&mut program, &options).unwrap();
        assert_eq!(info.main_info().locals[0].slot, 0);
    }
}
