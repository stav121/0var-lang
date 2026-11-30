//! Abstract syntax tree.
//!
//! The parser builds the tree; the semantic pass ([`crate::sema`]) fills in
//! the resolution fields (`Entity::slot`, `Expr::ty`) that the code generator
//! reads.

use crate::{
    span::Span,
    types::{EntityKind, Type},
};

#[derive(Debug, Clone, Default)]
pub struct Program {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone)]
pub enum Item {
    Function(Function),
    Main(MainBlock),
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Item::Function(f) => f.span,
            Item::Main(m) => m.span,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Function {
    /// The `f$N` in the header.
    pub name: Entity,
    pub params: Vec<Param>,
    /// `None` when the header has no `-> type`.
    pub ret: Option<Type>,
    pub body: Block,
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub entity: Entity,
    pub ty: Type,
}

#[derive(Debug, Clone)]
pub struct MainBlock {
    pub body: Block,
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
    /// Span of the closing `}`.
    pub close: Span,
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    /// `int v$0 = 1;` or `int c$0 = 1;`
    Decl {
        entity: Entity,
        ty: Type,
        init: Option<Expr>,
        doc: Option<String>,
    },
    /// `v$0 = e;`, `v$0 += e;`, `v$0[i] = e;`
    Assign {
        target: LValue,
        /// Operator of a compound assignment (`+=` is `Some(Add)`).
        op: Option<BinOp>,
        value: Expr,
    },
    /// `if (c) { } else { }`. An `else if` is an else block holding one `If`.
    If {
        cond: Expr,
        then_block: Block,
        else_block: Option<Block>,
    },
    While {
        cond: Expr,
        body: Block,
    },
    Break,
    Continue,
    Return(Option<Expr>),
    Describe {
        target: Entity,
        text: String,
    },
    Expr(Expr),
}

/// Assignment target: an entity followed by zero or more indices.
#[derive(Debug, Clone)]
pub struct LValue {
    pub entity: Entity,
    pub indices: Vec<Expr>,
}

/// A reference to `v$N`, `c$N` or `f$N`.
#[derive(Debug, Clone)]
pub struct Entity {
    pub kind: EntityKind,
    pub number: u32,
    pub span: Span,
    /// Filled by the semantic pass: the local slot for variables and
    /// constants, the function index for functions.
    pub slot: Option<u32>,
}

impl Entity {
    pub fn new(kind: EntityKind, number: u32, span: Span) -> Self {
        Entity {
            kind,
            number,
            span,
            slot: None,
        }
    }

    pub fn name(&self) -> String {
        self.kind.name(self.number)
    }
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    /// Filled by the semantic pass.
    pub ty: Type,
    /// Height of the expression tree (1 for a leaf). The parser limits it so
    /// that the recursive passes cannot overflow the native stack.
    pub height: u32,
}

impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        let child = |e: &Expr| e.height;
        let max_of = |items: &[Expr]| items.iter().map(child).max().unwrap_or(0);
        let below = match &kind {
            ExprKind::Int(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Entity(_) => 0,
            ExprKind::Array(items) => max_of(items),
            ExprKind::Index { target, index } => child(target).max(child(index)),
            ExprKind::Unary { operand, .. } => child(operand),
            ExprKind::Binary { left, right, .. } | ExprKind::Logical { left, right, .. } => {
                child(left).max(child(right))
            }
            ExprKind::Call { args, .. } | ExprKind::Builtin { args, .. } => max_of(args),
        };
        Expr {
            kind,
            span,
            ty: Type::Unknown,
            height: below + 1,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Str(String),
    Bool(bool),
    /// A variable or constant read.
    Entity(Entity),
    Array(Vec<Expr>),
    Index {
        target: Box<Expr>,
        index: Box<Expr>,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Logical {
        op: LogicOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        callee: Entity,
        args: Vec<Expr>,
    },
    Builtin {
        builtin: Builtin,
        args: Vec<Expr>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Gt => ">",
            BinOp::Le => "<=",
            BinOp::Ge => ">=",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicOp {
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    /// `print(x)`: write a value and a newline.
    Print,
    /// `read()`: one line from standard input, without the newline.
    Read,
    /// `len(x)`: characters in a string or elements in an array.
    Len,
    /// `push(a, x)`: a copy of array `a` with `x` appended.
    Push,
    /// `int(x)`: convert a string, int or bool to int.
    ToInt,
    /// `str(x)`: convert any value to its printed form.
    ToStr,
}

impl Builtin {
    pub fn name(self) -> &'static str {
        match self {
            Builtin::Print => "print",
            Builtin::Read => "read",
            Builtin::Len => "len",
            Builtin::Push => "push",
            Builtin::ToInt => "int",
            Builtin::ToStr => "str",
        }
    }
}
