//! Recursive descent parser.
//!
//! On a syntax error inside a block, the parser records the error, skips to
//! the end of the statement and continues, so one run reports several
//! independent mistakes.

pub mod ast;

use crate::{
    diagnostics::Diagnostic,
    lexer::{self, Token, TokenKind},
    span::Span,
    types::{EntityKind, Type},
};
use ast::*;

/// Stop collecting errors after this many; later ones are usually noise.
const MAX_ERRORS: usize = 50;

/// Deepest allowed nesting of parentheses, blocks and unary operators.
pub const MAX_NESTING: usize = 64;

/// Tallest allowed expression tree (a sum of 600 terms is 600 tall).
pub const MAX_EXPR_HEIGHT: u32 = 512;

/// Parse source text. Lexer errors are returned without attempting a parse.
pub fn parse(source: &str) -> (Program, Vec<Diagnostic>) {
    let (tokens, lex_errors) = lexer::tokenize(source);
    if !lex_errors.is_empty() {
        return (Program::default(), lex_errors);
    }
    parse_tokens(tokens)
}

/// Parse a token stream (as returned by [`lexer::tokenize`]).
pub fn parse_tokens(tokens: Vec<Token>) -> (Program, Vec<Diagnostic>) {
    let tokens = tokens
        .into_iter()
        .filter(|t| !matches!(t.kind, TokenKind::LineComment(_)))
        .collect();
    let mut parser = Parser {
        tokens,
        pos: 0,
        errors: Vec::new(),
        nesting: 0,
    };
    let program = parser.program();
    (program, parser.errors)
}

/// Marker for "an error was recorded; unwind to the recovery point".
struct Failed;

type PResult<T> = Result<T, Failed>;

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    errors: Vec<Diagnostic>,
    /// Current recursion depth through `expr`, `unary` and `block`.
    nesting: usize,
}

impl Parser {
    // ---- token helpers ----

    fn peek(&self) -> &TokenKind {
        &self.tokens[self.pos].kind
    }

    fn peek_at(&self, n: usize) -> &TokenKind {
        let i = (self.pos + n).min(self.tokens.len() - 1);
        &self.tokens[i].kind
    }

    fn span(&self) -> Span {
        self.tokens[self.pos].span
    }

    fn prev_span(&self) -> Span {
        self.tokens[self.pos.saturating_sub(1)].span
    }

    fn at(&self, kind: &TokenKind) -> bool {
        self.peek() == kind
    }

    fn at_eof(&self) -> bool {
        self.at(&TokenKind::Eof)
    }

    fn bump(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        token
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn error(&mut self, diagnostic: Diagnostic) -> Failed {
        if self.errors.len() < MAX_ERRORS {
            self.errors.push(diagnostic);
        }
        Failed
    }

    fn expected(&mut self, what: &str) -> Failed {
        let found = self.peek().to_string();
        let span = self.span();
        self.error(Diagnostic::error(
            format!("expected {}, found {}", what, found),
            span,
        ))
    }

    fn expect(&mut self, kind: TokenKind) -> PResult<Span> {
        if self.at(&kind) {
            Ok(self.bump().span)
        } else {
            Err(self.expected(&format!("'{}'", kind)))
        }
    }

    /// `;` at the end of a statement. Points the error at the previous token,
    /// which is where the semicolon is missing.
    fn expect_semicolon(&mut self) -> PResult<Span> {
        if self.at(&TokenKind::Semicolon) {
            return Ok(self.bump().span);
        }
        let prev = self.prev_span();
        let found = self.peek().to_string();
        Err(self.error(
            Diagnostic::error(format!("expected ';' after this, found {}", found), prev)
                .with_help("every statement ends with ';'"),
        ))
    }

    fn docs(&mut self) -> Option<String> {
        let mut lines = Vec::new();
        while let TokenKind::DocComment(text) = self.peek() {
            lines.push(text.clone());
            self.bump();
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    // ---- limits ----

    /// Run `f` one nesting level deeper, failing past [`MAX_NESTING`].
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        if self.nesting >= MAX_NESTING {
            let span = self.span();
            return Err(self.error(
                Diagnostic::error(
                    format!("code is nested too deeply (limit {} levels)", MAX_NESTING),
                    span,
                )
                .with_help("move part of the expression into a variable or a function"),
            ));
        }
        self.nesting += 1;
        let result = f(self);
        self.nesting -= 1;
        result
    }

    fn check_height(&mut self, expr: Expr) -> PResult<Expr> {
        if expr.height <= MAX_EXPR_HEIGHT {
            return Ok(expr);
        }
        let span = expr.span;
        Err(self.error(
            Diagnostic::error(
                format!("expression is too long (limit {} levels)", MAX_EXPR_HEIGHT),
                span,
            )
            .with_help("split it into several statements using variables"),
        ))
    }

    // ---- recovery ----

    /// Skip to the end of the current statement: past the next `;` at this
    /// nesting level, or up to (not past) the `}` that closes the block.
    fn sync_statement(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                TokenKind::Eof => return,
                TokenKind::Semicolon if depth == 0 => {
                    self.bump();
                    return;
                }
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                    if depth == 0 {
                        self.bump();
                        return;
                    }
                }
                _ => {}
            }
            self.bump();
        }
    }

    /// Skip to the next top-level `fn` or `main`.
    fn sync_item(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                TokenKind::Eof => return,
                TokenKind::Fn | TokenKind::Main if depth == 0 => return,
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.bump();
        }
    }

    // ---- items ----

    fn program(&mut self) -> Program {
        let mut items = Vec::new();
        loop {
            let doc = self.docs();
            let result = match self.peek() {
                TokenKind::Eof => break,
                TokenKind::Fn => self.function(doc).map(Item::Function),
                TokenKind::Main => self.main_block(doc).map(Item::Main),
                TokenKind::TyInt | TokenKind::TyStr | TokenKind::TyBool => {
                    let span = self.span();
                    Err(self.error(
                        Diagnostic::error("declarations must be inside main or a function", span)
                            .with_help("move this declaration into the main block"),
                    ))
                }
                _ => Err(self.expected("'fn' or 'main'")),
            };
            match result {
                Ok(item) => items.push(item),
                Err(Failed) => self.sync_item(),
            }
        }
        Program { items }
    }

    fn function(&mut self, doc: Option<String>) -> PResult<Function> {
        let start = self.expect(TokenKind::Fn)?;
        let name = match self.peek().clone() {
            TokenKind::Func(n) => Entity::new(EntityKind::Function, n, self.bump().span),
            TokenKind::Var(_) | TokenKind::Const(_) => {
                let span = self.span();
                return Err(self.error(
                    Diagnostic::error("function names use the f$ prefix", span)
                        .with_help("write for example 'fn f$0(...)'"),
                ));
            }
            _ => return Err(self.expected("a function entity (f$N)")),
        };

        self.expect(TokenKind::LParen)?;
        let mut params = Vec::new();
        if !self.at(&TokenKind::RParen) {
            loop {
                params.push(self.param()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen)?;

        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.ty()?)
        } else {
            None
        };
        let body = self.block()?;
        let span = start.to(body.span);
        Ok(Function {
            name,
            params,
            ret,
            body,
            doc,
            span,
        })
    }

    fn param(&mut self) -> PResult<Param> {
        match self.peek().clone() {
            TokenKind::Var(n) => {
                let entity = Entity::new(EntityKind::Variable, n, self.bump().span);
                let ty = self.ty()?;
                Ok(Param { entity, ty })
            }
            TokenKind::TyInt | TokenKind::TyStr | TokenKind::TyBool => {
                let span = self.span();
                Err(self.error(
                    Diagnostic::error("parameters are written name first, then type", span)
                        .with_help("write 'v$0 int', not 'int v$0'"),
                ))
            }
            TokenKind::Const(_) => {
                let span = self.span();
                Err(self.error(Diagnostic::error(
                    "parameters must be variables (v$N), not constants",
                    span,
                )))
            }
            _ => Err(self.expected("a parameter (v$N type)")),
        }
    }

    fn main_block(&mut self, doc: Option<String>) -> PResult<MainBlock> {
        let start = self.expect(TokenKind::Main)?;
        let body = self.block()?;
        let span = start.to(body.span);
        Ok(MainBlock { body, doc, span })
    }

    fn ty(&mut self) -> PResult<Type> {
        let mut ty = match self.peek() {
            TokenKind::TyInt => Type::Int,
            TokenKind::TyStr => Type::Str,
            TokenKind::TyBool => Type::Bool,
            _ => return Err(self.expected("a type (int, str, bool)")),
        };
        self.bump();
        while self.at(&TokenKind::LBracket) && self.peek_at(1) == &TokenKind::RBracket {
            self.bump();
            self.bump();
            ty = Type::array_of(ty);
        }
        Ok(ty)
    }

    // ---- statements ----

    fn block(&mut self) -> PResult<Block> {
        self.nested(Self::block_inner)
    }

    fn block_inner(&mut self) -> PResult<Block> {
        let start = self.expect(TokenKind::LBrace)?;
        let mut stmts = Vec::new();
        loop {
            let doc = self.docs();
            if self.at(&TokenKind::RBrace) || self.at_eof() {
                break;
            }
            match self.statement(doc) {
                Ok(stmt) => stmts.push(stmt),
                Err(Failed) => self.sync_statement(),
            }
        }
        let end = self.expect(TokenKind::RBrace)?;
        Ok(Block {
            stmts,
            span: start.to(end),
            close: end,
        })
    }

    fn statement(&mut self, doc: Option<String>) -> PResult<Stmt> {
        let start = self.span();
        let kind = match self.peek() {
            TokenKind::TyInt | TokenKind::TyStr | TokenKind::TyBool
                if self.peek_at(1) != &TokenKind::LParen =>
            {
                self.declaration(doc)?
            }
            TokenKind::If => self.if_statement()?,
            TokenKind::While => {
                self.bump();
                let cond = self.condition()?;
                let body = self.block()?;
                StmtKind::While { cond, body }
            }
            TokenKind::Break => {
                self.bump();
                self.expect_semicolon()?;
                StmtKind::Break
            }
            TokenKind::Continue => {
                self.bump();
                self.expect_semicolon()?;
                StmtKind::Continue
            }
            TokenKind::Ret => {
                self.bump();
                let value = if self.at(&TokenKind::Semicolon) {
                    None
                } else {
                    Some(self.expr()?)
                };
                self.expect_semicolon()?;
                StmtKind::Return(value)
            }
            TokenKind::Describe => self.describe()?,
            TokenKind::LBrace => {
                let span = self.span();
                return Err(self.error(Diagnostic::error(
                    "a block must belong to if, while, a function or main",
                    span,
                )));
            }
            _ => self.expression_statement()?,
        };
        Ok(Stmt {
            kind,
            span: start.to(self.prev_span()),
        })
    }

    fn declaration(&mut self, doc: Option<String>) -> PResult<StmtKind> {
        let ty = self.ty()?;
        let entity = match self.peek().clone() {
            TokenKind::Var(n) => Entity::new(EntityKind::Variable, n, self.bump().span),
            TokenKind::Const(n) => Entity::new(EntityKind::Constant, n, self.bump().span),
            TokenKind::Func(_) => {
                let span = self.span();
                return Err(self.error(
                    Diagnostic::error("functions are declared with 'fn'", span)
                        .with_help("write 'fn f$0(...) -> int { ... }' at the top level"),
                ));
            }
            _ => return Err(self.expected("a variable (v$N) or constant (c$N)")),
        };
        let init = if self.eat(&TokenKind::Assign) {
            Some(self.expr()?)
        } else {
            None
        };
        if entity.kind == EntityKind::Constant && init.is_none() {
            let span = entity.span;
            let name = entity.name();
            return Err(self.error(
                Diagnostic::error(format!("constant {} must be initialized", name), span)
                    .with_help(format!("write '{} {} = value;'", ty, name)),
            ));
        }
        self.expect_semicolon()?;
        Ok(StmtKind::Decl {
            entity,
            ty,
            init,
            doc,
        })
    }

    fn condition(&mut self) -> PResult<Expr> {
        self.expect(TokenKind::LParen)?;
        let cond = self.expr()?;
        self.expect(TokenKind::RParen)?;
        Ok(cond)
    }

    fn if_statement(&mut self) -> PResult<StmtKind> {
        self.expect(TokenKind::If)?;
        let cond = self.condition()?;
        let then_block = self.block()?;
        let else_block = if self.eat(&TokenKind::Else) {
            if self.at(&TokenKind::If) {
                let start = self.span();
                let nested = self.if_statement()?;
                let span = start.to(self.prev_span());
                Some(Block {
                    stmts: vec![Stmt { kind: nested, span }],
                    span,
                    close: self.prev_span(),
                })
            } else {
                Some(self.block()?)
            }
        } else {
            None
        };
        Ok(StmtKind::If {
            cond,
            then_block,
            else_block,
        })
    }

    fn describe(&mut self) -> PResult<StmtKind> {
        self.expect(TokenKind::Describe)?;
        self.expect(TokenKind::LParen)?;
        let target = match self.peek().clone() {
            TokenKind::Var(n) => Entity::new(EntityKind::Variable, n, self.bump().span),
            TokenKind::Const(n) => Entity::new(EntityKind::Constant, n, self.bump().span),
            TokenKind::Func(n) => Entity::new(EntityKind::Function, n, self.bump().span),
            _ => return Err(self.expected("an entity (v$N, c$N or f$N)")),
        };
        self.expect(TokenKind::Comma)?;
        let text = match self.peek().clone() {
            TokenKind::Str(s) => {
                self.bump();
                s
            }
            _ => return Err(self.expected("a string literal")),
        };
        self.expect(TokenKind::RParen)?;
        self.expect_semicolon()?;
        Ok(StmtKind::Describe { target, text })
    }

    fn expression_statement(&mut self) -> PResult<StmtKind> {
        let expr = self.expr()?;
        let op = match self.peek() {
            TokenKind::Assign => Some(None),
            TokenKind::PlusAssign => Some(Some(BinOp::Add)),
            TokenKind::MinusAssign => Some(Some(BinOp::Sub)),
            TokenKind::StarAssign => Some(Some(BinOp::Mul)),
            TokenKind::SlashAssign => Some(Some(BinOp::Div)),
            TokenKind::PercentAssign => Some(Some(BinOp::Mod)),
            _ => None,
        };
        let Some(op) = op else {
            self.expect_semicolon()?;
            return Ok(StmtKind::Expr(expr));
        };
        self.bump();
        let target = self.lvalue(expr)?;
        let value = self.expr()?;
        self.expect_semicolon()?;
        Ok(StmtKind::Assign { target, op, value })
    }

    /// Convert a parsed expression into an assignment target.
    fn lvalue(&mut self, expr: Expr) -> PResult<LValue> {
        let span = expr.span;
        let mut indices = Vec::new();
        let mut current = expr;
        loop {
            match current.kind {
                ExprKind::Index { target, index } => {
                    indices.push(*index);
                    current = *target;
                }
                ExprKind::Entity(entity) => {
                    indices.reverse();
                    return Ok(LValue { entity, indices });
                }
                _ => {
                    return Err(self.error(
                        Diagnostic::error("cannot assign to this expression", span).with_help(
                            "the left side of '=' must be a variable such as v$0 or v$0[1]",
                        ),
                    ))
                }
            }
        }
    }

    // ---- expressions, lowest precedence first ----

    pub(crate) fn expr(&mut self) -> PResult<Expr> {
        self.nested(Self::logical_or)
    }

    fn logical_or(&mut self) -> PResult<Expr> {
        let mut left = self.logical_and()?;
        while self.eat(&TokenKind::OrOr) {
            let right = self.logical_and()?;
            left = self.check_height(logical(LogicOp::Or, left, right))?;
        }
        Ok(left)
    }

    fn logical_and(&mut self) -> PResult<Expr> {
        let mut left = self.equality()?;
        while self.eat(&TokenKind::AndAnd) {
            let right = self.equality()?;
            left = self.check_height(logical(LogicOp::And, left, right))?;
        }
        Ok(left)
    }

    fn equality(&mut self) -> PResult<Expr> {
        let mut left = self.comparison()?;
        loop {
            let op = match self.peek() {
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::NotEq => BinOp::Ne,
                _ => return Ok(left),
            };
            self.bump();
            let right = self.comparison()?;
            left = self.check_height(binary(op, left, right))?;
        }
    }

    fn comparison(&mut self) -> PResult<Expr> {
        let mut left = self.additive()?;
        loop {
            let op = match self.peek() {
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::LtEq => BinOp::Le,
                TokenKind::GtEq => BinOp::Ge,
                _ => return Ok(left),
            };
            self.bump();
            let right = self.additive()?;
            left = self.check_height(binary(op, left, right))?;
        }
    }

    fn additive(&mut self) -> PResult<Expr> {
        let mut left = self.multiplicative()?;
        loop {
            let op = match self.peek() {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => return Ok(left),
            };
            self.bump();
            let right = self.multiplicative()?;
            left = self.check_height(binary(op, left, right))?;
        }
    }

    fn multiplicative(&mut self) -> PResult<Expr> {
        let mut left = self.unary()?;
        loop {
            let op = match self.peek() {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => return Ok(left),
            };
            self.bump();
            let right = self.unary()?;
            left = self.check_height(binary(op, left, right))?;
        }
    }

    fn unary(&mut self) -> PResult<Expr> {
        let op = match self.peek() {
            TokenKind::Minus => UnaryOp::Neg,
            TokenKind::Bang => UnaryOp::Not,
            _ => return self.postfix(),
        };
        let start = self.bump().span;
        let operand = self.nested(Self::unary)?;
        // Fold `-<literal>` so that negative literals are plain constants.
        if op == UnaryOp::Neg {
            if let ExprKind::Int(n) = operand.kind {
                if let Some(neg) = n.checked_neg() {
                    return Ok(Expr::new(ExprKind::Int(neg), start.to(operand.span)));
                }
            }
        }
        let span = start.to(operand.span);
        Ok(Expr::new(
            ExprKind::Unary {
                op,
                operand: Box::new(operand),
            },
            span,
        ))
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut expr = self.primary()?;
        while self.at(&TokenKind::LBracket) {
            self.bump();
            let index = self.expr()?;
            let end = self.expect(TokenKind::RBracket)?;
            let span = expr.span.to(end);
            expr = self.check_height(Expr::new(
                ExprKind::Index {
                    target: Box::new(expr),
                    index: Box::new(index),
                },
                span,
            ))?;
        }
        Ok(expr)
    }

    fn arguments(&mut self) -> PResult<(Vec<Expr>, Span)> {
        self.expect(TokenKind::LParen)?;
        let mut args = Vec::new();
        if !self.at(&TokenKind::RParen) {
            loop {
                args.push(self.expr()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        let end = self.expect(TokenKind::RParen)?;
        Ok((args, end))
    }

    fn primary(&mut self) -> PResult<Expr> {
        let start = self.span();
        let kind = match self.peek().clone() {
            TokenKind::Int(n) => {
                self.bump();
                ExprKind::Int(n)
            }
            TokenKind::Str(s) => {
                self.bump();
                ExprKind::Str(s)
            }
            TokenKind::True => {
                self.bump();
                ExprKind::Bool(true)
            }
            TokenKind::False => {
                self.bump();
                ExprKind::Bool(false)
            }
            TokenKind::Var(n) | TokenKind::Const(n) => {
                let kind = if matches!(self.peek(), TokenKind::Var(_)) {
                    EntityKind::Variable
                } else {
                    EntityKind::Constant
                };
                self.bump();
                if self.at(&TokenKind::LParen) {
                    let name = kind.name(n);
                    return Err(self.error(
                        Diagnostic::error(format!("{} is not a function", name), start)
                            .with_help("only functions (f$N) can be called"),
                    ));
                }
                ExprKind::Entity(Entity::new(kind, n, start))
            }
            TokenKind::Func(n) => {
                self.bump();
                if !self.at(&TokenKind::LParen) {
                    return Err(self.error(
                        Diagnostic::error(format!("function f${} must be called", n), start)
                            .with_help(format!("write f${}(...)", n)),
                    ));
                }
                let (args, end) = self.arguments()?;
                let callee = Entity::new(EntityKind::Function, n, start);
                return Ok(Expr::new(ExprKind::Call { callee, args }, start.to(end)));
            }
            TokenKind::Print
            | TokenKind::Read
            | TokenKind::Len
            | TokenKind::Push
            | TokenKind::TyInt
            | TokenKind::TyStr => {
                let builtin = match self.bump().kind {
                    TokenKind::Print => Builtin::Print,
                    TokenKind::Read => Builtin::Read,
                    TokenKind::Len => Builtin::Len,
                    TokenKind::Push => Builtin::Push,
                    TokenKind::TyInt => Builtin::ToInt,
                    _ => Builtin::ToStr,
                };
                let (args, end) = self.arguments()?;
                return Ok(Expr::new(
                    ExprKind::Builtin { builtin, args },
                    start.to(end),
                ));
            }
            TokenKind::LBracket => {
                self.bump();
                let mut items = Vec::new();
                while !self.at(&TokenKind::RBracket) {
                    items.push(self.expr()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                let end = self.expect(TokenKind::RBracket)?;
                return Ok(Expr::new(ExprKind::Array(items), start.to(end)));
            }
            TokenKind::LParen => {
                self.bump();
                let mut inner = self.expr()?;
                let end = self.expect(TokenKind::RParen)?;
                inner.span = start.to(end);
                return Ok(inner);
            }
            TokenKind::Describe => {
                return Err(self.error(Diagnostic::error(
                    "describe(...) is a statement and has no value",
                    start,
                )))
            }
            _ => return Err(self.expected("an expression")),
        };
        Ok(Expr::new(kind, start))
    }
}

fn binary(op: BinOp, left: Expr, right: Expr) -> Expr {
    let span = left.span.to(right.span);
    Expr::new(
        ExprKind::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        },
        span,
    )
}

fn logical(op: LogicOp, left: Expr, right: Expr) -> Expr {
    let span = left.span.to(right.span);
    Expr::new(
        ExprKind::Logical {
            op,
            left: Box::new(left),
            right: Box::new(right),
        },
        span,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(source: &str) -> Program {
        let (program, errors) = parse(source);
        assert!(errors.is_empty(), "unexpected errors: {:#?}", errors);
        program
    }

    fn parse_errors(source: &str) -> Vec<String> {
        parse(source).1.into_iter().map(|d| d.message).collect()
    }

    fn main_stmts(program: &Program) -> &[Stmt] {
        program
            .items
            .iter()
            .find_map(|item| match item {
                Item::Main(m) => Some(m.body.stmts.as_slice()),
                _ => None,
            })
            .expect("main block")
    }

    fn first_init(source: &str) -> Expr {
        let program = parse_ok(source);
        match &main_stmts(&program)[0].kind {
            StmtKind::Decl {
                init: Some(init), ..
            } => init.clone(),
            other => panic!("expected declaration, got {:?}", other),
        }
    }

    #[test]
    fn parses_function_with_and_without_return_type() {
        let program = parse_ok(
            "/// adds\nfn f$0(v$0 int, v$1 int[]) -> int { ret v$0; }\nfn f$1() { ret; }\nmain { }",
        );
        assert_eq!(program.items.len(), 3);
        let Item::Function(f) = &program.items[0] else {
            panic!()
        };
        assert_eq!(f.name.name(), "f$0");
        assert_eq!(f.params.len(), 2);
        assert_eq!(f.params[1].ty, Type::array_of(Type::Int));
        assert_eq!(f.ret, Some(Type::Int));
        assert_eq!(f.doc.as_deref(), Some("adds"));
        let Item::Function(g) = &program.items[1] else {
            panic!()
        };
        assert_eq!(g.ret, None);
    }

    #[test]
    fn respects_operator_precedence() {
        // 1 + 2 * 3 parses as 1 + (2 * 3)
        let expr = first_init("main { int v$0 = 1 + 2 * 3; }");
        let ExprKind::Binary { op, right, .. } = expr.kind else {
            panic!()
        };
        assert_eq!(op, BinOp::Add);
        assert!(matches!(
            right.kind,
            ExprKind::Binary { op: BinOp::Mul, .. }
        ));

        // a || b && c parses as a || (b && c)
        let expr = first_init("main { bool v$0 = true || false && true; }");
        let ExprKind::Logical { op, right, .. } = expr.kind else {
            panic!()
        };
        assert_eq!(op, LogicOp::Or);
        assert!(matches!(
            right.kind,
            ExprKind::Logical {
                op: LogicOp::And,
                ..
            }
        ));
    }

    #[test]
    fn folds_negative_literals_and_keeps_unary_minus_on_expressions() {
        assert!(matches!(
            first_init("main { int v$0 = -5; }").kind,
            ExprKind::Int(-5)
        ));
        let expr = first_init("main { int v$0 = -(2 + 3); }");
        assert!(matches!(
            expr.kind,
            ExprKind::Unary {
                op: UnaryOp::Neg,
                ..
            }
        ));
        let expr = first_init("main { int v$0 = 7 % -2; }");
        assert!(matches!(expr.kind, ExprKind::Binary { op: BinOp::Mod, .. }));
    }

    #[test]
    fn parses_arrays_indexing_and_builtins() {
        let expr = first_init("main { int v$0 = len(push([1, 2,], 3))[0]; }");
        assert!(matches!(expr.kind, ExprKind::Index { .. }));
        let expr = first_init("main { str v$0 = str(int(read())); }");
        assert!(matches!(
            expr.kind,
            ExprKind::Builtin {
                builtin: Builtin::ToStr,
                ..
            }
        ));
    }

    #[test]
    fn parses_assignments_including_compound_and_indexed() {
        let program = parse_ok("main { int[][] v$0; v$0[1][2] += 3; v$0 = []; }");
        let stmts = main_stmts(&program);
        let StmtKind::Assign { target, op, .. } = &stmts[1].kind else {
            panic!()
        };
        assert_eq!(target.indices.len(), 2);
        assert_eq!(*op, Some(BinOp::Add));
        assert!(matches!(stmts[2].kind, StmtKind::Assign { op: None, .. }));
    }

    #[test]
    fn parses_control_flow_across_lines() {
        let program = parse_ok(
            "main {\n  int v$0 = 1\n    + 2;\n  if (v$0 > 1) {\n  }\n  else if (v$0 < 0) {\n  } else {\n  }\n  while (true) { break; continue; }\n}",
        );
        let stmts = main_stmts(&program);
        let StmtKind::If { else_block, .. } = &stmts[1].kind else {
            panic!()
        };
        let nested = &else_block.as_ref().unwrap().stmts[0];
        assert!(matches!(
            nested.kind,
            StmtKind::If {
                else_block: Some(_),
                ..
            }
        ));
        assert!(matches!(stmts[2].kind, StmtKind::While { .. }));
    }

    #[test]
    fn attaches_doc_comments_to_declarations() {
        let program = parse_ok("main {\n/// first\n/// second\nint v$0 = 1;\n}");
        let StmtKind::Decl { doc, .. } = &main_stmts(&program)[0].kind else {
            panic!()
        };
        assert_eq!(doc.as_deref(), Some("first\nsecond"));
    }

    #[test]
    fn records_real_spans() {
        let source = "main {\n    int v$0 = 1 + 22;\n}";
        let expr = first_init(source);
        assert_eq!((expr.span.line, expr.span.column), (2, 15));
        assert_eq!(&source[expr.span.start..expr.span.end], "1 + 22");
    }

    #[test]
    fn recovers_and_reports_several_errors() {
        let errors = parse_errors("main {\n int v$0 = ;\n v$1 = 2\n print(1);\n int c$0;\n}");
        assert_eq!(errors.len(), 3, "{:?}", errors);
        assert_eq!(errors[0], "expected an expression, found ;");
        assert!(errors[1].starts_with("expected ';' after this"));
        assert_eq!(errors[2], "constant c$0 must be initialized");
    }

    #[test]
    fn gives_helpful_errors_for_common_mistakes() {
        assert_eq!(
            parse_errors("fn f$0(int v$0) { }"),
            vec!["parameters are written name first, then type"]
        );
        assert_eq!(
            parse_errors("int v$0 = 1;"),
            vec!["declarations must be inside main or a function"]
        );
        assert_eq!(
            parse_errors("main { v$0(1); }"),
            vec!["v$0 is not a function"]
        );
        assert_eq!(
            parse_errors("main { f$0; }"),
            vec!["function f$0 must be called"]
        );
        assert_eq!(
            parse_errors("main { 1 + 2 = 3; }"),
            vec!["cannot assign to this expression"]
        );
    }

    #[test]
    fn limits_nesting_and_expression_height() {
        let deep = format!("main {{ print({}1{}); }}", "(".repeat(80), ")".repeat(80));
        assert!(parse_errors(&deep)[0].starts_with("code is nested too deeply"));
        let long = format!("main {{ print(1{}); }}", " + 1".repeat(800));
        assert!(parse_errors(&long)[0].starts_with("expression is too long"));
        let blocks = format!("main {{ {} {} }}", "if (true) {".repeat(80), "}".repeat(80));
        assert!(parse_errors(&blocks)[0].starts_with("code is nested too deeply"));
        let ok = format!("main {{ print({}1{}); }}", "(".repeat(50), ")".repeat(50));
        parse_ok(&ok);
    }

    #[test]
    fn returns_lexer_errors_without_parsing() {
        let (program, errors) = parse("main { int v$0 = 1 @ 2; }");
        assert!(program.items.is_empty());
        assert_eq!(errors.len(), 1);
    }
}
