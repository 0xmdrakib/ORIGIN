use crate::diagnostic::{Diagnostic, Span};
use crate::lexer::{Token, TokenKind as K};
use crate::syntax::*;
use std::collections::BTreeSet;

pub fn parse(source: &str, tokens: &[Token]) -> Result<Program, Diagnostic> {
    Parser::new(source, tokens).program()
}

pub(crate) fn recover(
    source: &str,
    tokens: &[Token],
    limit: usize,
) -> (Program, Vec<Diagnostic>, bool) {
    let mut parser = Parser::new(source, tokens);
    parser.recovering = true;
    parser.diagnostic_limit = limit;
    let program = parser.program().expect("recovering parser records errors");
    (program, parser.diagnostics, parser.truncated)
}

pub(crate) fn format_tokens(
    source: &str,
    tokens: &[Token],
) -> Result<(Vec<Token>, BTreeSet<usize>), Diagnostic> {
    let mut parser = Parser::new(source, tokens);
    parser.type_angles = Some(BTreeSet::new());
    parser.program()?;
    let mut normalized = parser.tokens;
    normalized.extend(tokens.iter().filter(|t| t.kind == K::Comment).cloned());
    normalized.sort_by_key(|t| (t.span.start, t.span.end));
    Ok((normalized, parser.type_angles.expect("layout tracking")))
}

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    index: usize,
    depth: usize,
    statement_depth: usize,
    recovering: bool,
    diagnostics: Vec<Diagnostic>,
    diagnostic_limit: usize,
    truncated: bool,
    type_angles: Option<BTreeSet<usize>>,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str, tokens: &[Token]) -> Self {
        Self {
            source,
            tokens: tokens
                .iter()
                .filter(|t| !matches!(t.kind, K::Whitespace | K::Comment))
                .cloned()
                .collect(),
            index: 0,
            depth: 0,
            statement_depth: 0,
            recovering: false,
            diagnostics: Vec::new(),
            diagnostic_limit: crate::diagnostic::DIAGNOSTIC_LIMIT,
            truncated: false,
            type_angles: None,
        }
    }
}

fn node(kind: ExprKind, span: Span) -> Result<Expr, Diagnostic> {
    let depth = 1 + match &kind {
        ExprKind::Unary { operand, .. } => operand.depth,
        ExprKind::Binary { left, right, .. } => left.depth.max(right.depth),
        ExprKind::Call { arguments, .. } => arguments.iter().map(|a| a.depth).max().unwrap_or(0),
        ExprKind::List { elements } => elements.iter().map(|a| a.depth).max().unwrap_or(0),
        ExprKind::Index { collection, index } => collection.depth.max(index.depth),
        ExprKind::Field { record, .. } => record.depth,
        ExprKind::Propagate { operand, .. } => operand.depth,
        ExprKind::Construct { fields, .. } | ExprKind::Variant { fields, .. } => {
            fields.iter().map(|f| f.value.depth).max().unwrap_or(0)
        }
        _ => 0,
    };
    if depth > 128 {
        return Err(Diagnostic::new(
            "E0102",
            "expression tree exceeds prototype depth limit (128)",
            span,
        ));
    }
    Ok(Expr { kind, span, depth })
}

fn statement_start(kind: K) -> bool {
    matches!(
        kind,
        K::Record
            | K::Opaque
            | K::Resource
            | K::Enum
            | K::Match
            | K::Import
            | K::Fn
            | K::Let
            | K::Using
            | K::Var
            | K::If
            | K::While
            | K::For
            | K::Return
            | K::Break
            | K::Continue
    )
}

impl Parser<'_> {
    fn current(&self) -> &Token {
        &self.tokens[self.index]
    }
    fn at(&self, kind: K) -> bool {
        self.current().kind == kind
    }
    fn bump(&mut self) -> Token {
        let token = self.current().clone();
        if token.kind != K::Eof {
            self.index += 1;
        }
        token
    }
    fn eat(&mut self, kind: K) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, kind: K) -> Result<Token, Diagnostic> {
        if self.at(kind) {
            Ok(self.bump())
        } else {
            Err(Diagnostic::new(
                "E0100",
                format!("expected {kind:?}, found {:?}", self.current().kind),
                self.current().span,
            )
            .help("check punctuation and the experimental grammar in docs/LANGUAGE_SPEC.md"))
        }
    }
    fn name(&mut self) -> Result<Name, Diagnostic> {
        let token = self.expect(K::Identifier)?;
        Ok(Name {
            text: self.source[token.span.start..token.span.end].into(),
            span: token.span,
        })
    }
    fn ty(&mut self) -> Result<Type, Diagnostic> {
        self.type_at(0)
    }
    fn type_at(&mut self, depth: usize) -> Result<Type, Diagnostic> {
        if depth > 32 {
            return Err(Diagnostic::new(
                "E0108",
                "type nesting exceeds prototype limit (32)",
                self.current().span,
            ));
        }
        let first = self.name()?;
        if first.text == "Fn" && self.eat(K::LeftParen) {
            let mut parameters = Vec::new();
            while !self.at(K::RightParen) {
                if parameters.len() >= 32 {
                    return Err(Diagnostic::new(
                        "E0108",
                        "function type exceeds 32 parameters",
                        first.span,
                    ));
                }
                parameters.push(self.type_at(depth + 1)?);
                if !self.eat(K::Comma) {
                    break;
                }
            }
            self.expect(K::RightParen)?;
            self.expect(K::Arrow)?;
            return Ok(Type::Function {
                parameters,
                result: Box::new(self.type_at(depth + 1)?),
            });
        }
        let (name, qualifier) = if self.eat(K::Dot) {
            (self.name()?, Some(first))
        } else {
            (first, None)
        };
        let arguments = if self.at(K::Less) {
            self.type_arguments(depth)?
        } else {
            Vec::new()
        };
        if qualifier.is_none() {
            let scalar = match name.text.as_str() {
                "Int" => Some(Type::Int),
                "Bool" => Some(Type::Bool),
                "Text" => Some(Type::Text),
                "Unit" => Some(Type::Unit),
                _ => None,
            };
            if let Some(ty) = scalar {
                if !arguments.is_empty() {
                    return Err(Diagnostic::new(
                        "E0240",
                        "primitive types do not accept type arguments",
                        name.span,
                    ));
                }
                return Ok(ty);
            }
            if name.text == "List" {
                if arguments.len() != 1 {
                    return Err(Diagnostic::new(
                        "E0240",
                        "List requires exactly one type argument",
                        name.span,
                    ));
                }
                return Ok(Type::List(Box::new(arguments.into_iter().next().unwrap())));
            }
        }
        Ok(Type::Named {
            name,
            qualifier,
            arguments,
        })
    }
    fn angle_open(&mut self) -> Result<(), Diagnostic> {
        let opening = self.expect(K::Less)?;
        if let Some(angles) = &mut self.type_angles {
            angles.insert(opening.span.start);
        }
        Ok(())
    }
    fn angle_close(&mut self) -> Result<(), Diagnostic> {
        // Split maximal-munch >= only in a type-close context.
        if self.at(K::GreaterEqual) {
            let span = self.current().span;
            self.tokens[self.index] = Token {
                kind: K::Greater,
                span: Span::new(span.start, span.start + 1),
            };
            self.tokens.insert(
                self.index + 1,
                Token {
                    kind: K::Equal,
                    span: Span::new(span.start + 1, span.end),
                },
            );
        }
        let closing = self.expect(K::Greater)?;
        if let Some(angles) = &mut self.type_angles {
            angles.insert(closing.span.start);
        }
        Ok(())
    }
    fn type_arguments(&mut self, depth: usize) -> Result<Vec<Type>, Diagnostic> {
        self.angle_open()?;
        let mut arguments = vec![self.type_at(depth + 1)?];
        while self.eat(K::Comma) {
            if arguments.len() >= 32 {
                return Err(Diagnostic::new(
                    "E0240",
                    "type argument limit is 32",
                    self.current().span,
                ));
            }
            arguments.push(self.type_at(depth + 1)?);
        }
        self.angle_close()?;
        Ok(arguments)
    }
    fn type_parameters(&mut self) -> Result<Vec<Name>, Diagnostic> {
        if !self.at(K::Less) {
            return Ok(Vec::new());
        }
        self.angle_open()?;
        let mut parameters = vec![self.name()?];
        while self.eat(K::Comma) {
            if parameters.len() >= 32 {
                return Err(Diagnostic::new(
                    "E0240",
                    "type parameter limit is 32",
                    self.current().span,
                ));
            }
            parameters.push(self.name()?);
        }
        self.angle_close()?;
        Ok(parameters)
    }
    fn program(&mut self) -> Result<Program, Diagnostic> {
        let mut program = Program {
            span: Span::new(0, self.source.len()),
            imports: Vec::new(),
            functions: Vec::new(),
            records: Vec::new(),
            enums: Vec::new(),
            opaques: Vec::new(),
            resources: Vec::new(),
            statements: Vec::new(),
        };
        while !self.at(K::Eof) {
            if self.stop_at_limit() {
                break;
            }
            let start = self.index;
            let result = if self.at(K::Resource) {
                self.opaque_decl().map(|item| program.resources.push(item))
            } else if self.at(K::Opaque) {
                self.opaque_decl().map(|item| program.opaques.push(item))
            } else if self.at(K::Enum) {
                self.enum_decl().map(|item| program.enums.push(item))
            } else if self.at(K::Record) {
                self.record().map(|item| program.records.push(item))
            } else if self.at(K::Import) {
                self.import().map(|item| program.imports.push(item))
            } else if self.at(K::Fn)
                && !self
                    .tokens
                    .get(self.index + 1)
                    .is_some_and(|t| t.kind == K::LeftBracket)
            {
                self.function().map(|item| program.functions.push(item))
            } else {
                self.statement().map(|item| program.statements.push(item))
            };
            if let Err(error) = result {
                self.recover_error(error, start, false)?;
            }
        }
        Ok(program)
    }
    fn opaque_decl(&mut self) -> Result<OpaqueDecl, Diagnostic> {
        let start = self.current().span.start;
        if !self.eat(K::Resource) {
            self.expect(K::Opaque)?;
        }
        let name = self.name()?;
        let end = self.expect(K::Semicolon)?.span.end;
        Ok(OpaqueDecl {
            name,
            span: Span::new(start, end),
        })
    }
    fn enum_decl(&mut self) -> Result<EnumDecl, Diagnostic> {
        let start = self.expect(K::Enum)?.span.start;
        let name = self.name()?;
        let type_parameters = self.type_parameters()?;
        self.expect(K::LeftBrace)?;
        let mut variants = Vec::new();
        while !self.at(K::RightBrace) {
            let name = self.name()?;
            let start = name.span.start;
            let fields = if self.eat(K::LeftBrace) {
                let fields = self.declared_fields()?;
                self.expect(K::RightBrace)?;
                fields
            } else {
                Vec::new()
            };
            let end = self.tokens[self.index - 1].span.end;
            variants.push(VariantDecl {
                name,
                fields,
                span: Span::new(start, end),
            });
            if !self.eat(K::Comma) {
                break;
            }
        }
        let end = self.expect(K::RightBrace)?.span.end;
        Ok(EnumDecl {
            name,
            type_parameters,
            variants,
            span: Span::new(start, end),
        })
    }
    fn declared_fields(&mut self) -> Result<Vec<RecordField>, Diagnostic> {
        let mut fields = Vec::new();
        while !self.at(K::RightBrace) {
            let name = self.name()?;
            self.expect(K::Colon)?;
            fields.push(RecordField {
                name,
                ty: self.ty()?,
            });
            if !self.eat(K::Comma) {
                break;
            }
        }
        Ok(fields)
    }
    fn record(&mut self) -> Result<RecordDecl, Diagnostic> {
        let start = self.expect(K::Record)?.span.start;
        let name = self.name()?;
        let type_parameters = self.type_parameters()?;
        self.expect(K::LeftBrace)?;
        let fields = self.declared_fields()?;
        let end = self.expect(K::RightBrace)?.span.end;
        Ok(RecordDecl {
            name,
            type_parameters,
            fields,
            span: Span::new(start, end),
        })
    }
    fn import(&mut self) -> Result<Import, Diagnostic> {
        let start = self.expect(K::Import)?.span.start;
        let token = self.expect(K::String)?;
        let path = serde_json::from_str(&self.source[token.span.start..token.span.end])
            .map_err(|e| Diagnostic::new("E0003", e.to_string(), token.span))?;
        self.expect(K::As)?;
        let alias = self.name()?;
        let end = self.expect(K::Semicolon)?.span.end;
        Ok(Import {
            path,
            path_span: token.span,
            alias,
            span: Span::new(start, end),
        })
    }
    fn function(&mut self) -> Result<Function, Diagnostic> {
        let start = self.expect(K::Fn)?.span.start;
        let name = self.name()?;
        let type_parameters = self.type_parameters()?;
        self.expect(K::LeftParen)?;
        let mut params = Vec::new();
        if !self.at(K::RightParen) {
            loop {
                let name = self.name()?;
                self.expect(K::Colon)?;
                params.push(Param {
                    name,
                    ty: self.ty()?,
                });
                if !self.eat(K::Comma) {
                    break;
                }
            }
        }
        self.expect(K::RightParen)?;
        let result = if self.eat(K::Arrow) {
            self.ty()?
        } else {
            Type::Unit
        };
        let body = self.block()?;
        let end = body.span.end;
        Ok(Function {
            name,
            type_parameters,
            params,
            result,
            body,
            span: Span::new(start, end),
        })
    }
    fn statement(&mut self) -> Result<Stmt, Diagnostic> {
        if self.statement_depth >= 64 {
            return Err(Diagnostic::new(
                "E0105",
                "statement nesting exceeds prototype limit (64)",
                self.current().span,
            ));
        }
        self.statement_depth += 1;
        let result = self.statement_inner();
        self.statement_depth -= 1;
        result
    }
    fn block(&mut self) -> Result<Block, Diagnostic> {
        let start = self.expect(K::LeftBrace)?.span.start;
        let mut statements = Vec::new();
        while !self.at(K::RightBrace) && !self.at(K::Eof) {
            if self.stop_at_limit() {
                break;
            }
            let start = self.index;
            match self.statement() {
                Ok(statement) => statements.push(statement),
                Err(error) => self.recover_error(error, start, true)?,
            }
        }
        let end = self.expect(K::RightBrace)?.span.end;
        Ok(Block {
            statements,
            span: Span::new(start, end),
        })
    }
    fn stop_at_limit(&mut self) -> bool {
        if self.recovering && self.diagnostics.len() >= self.diagnostic_limit && !self.at(K::Eof) {
            self.truncated = true;
            self.index = self.tokens.len() - 1;
            true
        } else {
            false
        }
    }
    fn recover_error(
        &mut self,
        error: Diagnostic,
        start: usize,
        in_block: bool,
    ) -> Result<(), Diagnostic> {
        if !self.recovering {
            return Err(error);
        }
        // expression() may already have consumed the next declaration/closing
        // brace as its unexpected token. Give that boundary back to its owner.
        if self.index > start + 1 {
            let previous = &self.tokens[self.index - 1];
            if previous.span == error.span
                && (statement_start(previous.kind) || previous.kind == K::RightBrace)
            {
                self.index -= 1;
            }
        }
        if self.diagnostics.len() < self.diagnostic_limit {
            self.diagnostics.push(error);
        } else {
            self.truncated = true;
        }
        self.synchronize(start, in_block);
        Ok(())
    }
    fn synchronize(&mut self, start: usize, in_block: bool) {
        let mut braces: usize = 0;
        let mut delimiters: usize = 0;
        for token in &self.tokens[start..self.index] {
            match token.kind {
                K::LeftBrace => braces += 1,
                K::RightBrace => braces = braces.saturating_sub(1),
                K::LeftParen | K::LeftBracket => delimiters += 1,
                K::RightParen | K::RightBracket => delimiters = delimiters.saturating_sub(1),
                _ => {}
            }
        }
        if braces == 0 && self.index > start && self.tokens[self.index - 1].kind == K::Semicolon {
            return;
        }
        while !self.at(K::Eof) {
            let kind = self.current().kind;
            if braces == 0 {
                if kind == K::RightBrace && in_block {
                    return;
                }
                let on_next_line = self.index > start
                    && self.source[self.tokens[self.index - 1].span.end..self.current().span.start]
                        .contains('\n');
                let next_statement = statement_start(kind)
                    || (on_next_line
                        && matches!(
                            kind,
                            K::Identifier
                                | K::Integer
                                | K::String
                                | K::True
                                | K::False
                                | K::LeftParen
                                | K::LeftBracket
                                | K::Minus
                                | K::Bang
                        ));
                if self.index > start && next_statement && (delimiters == 0 || on_next_line) {
                    return;
                }
                if kind == K::Semicolon {
                    self.bump();
                    return;
                }
            }
            self.bump();
            match kind {
                K::LeftBrace => braces += 1,
                K::RightBrace if braces > 0 => {
                    braces -= 1;
                    if braces == 0 {
                        return;
                    }
                }
                K::LeftParen | K::LeftBracket => delimiters += 1,
                K::RightParen | K::RightBracket => delimiters = delimiters.saturating_sub(1),
                _ => {}
            }
        }
    }
    fn using_statement(&mut self, start: usize) -> Result<Stmt, Diagnostic> {
        let name = self.name()?;
        self.expect(K::Equal)?;
        let value = self.expression(0)?;
        let body = self.block()?;
        self.expect(K::Else)?;
        let error = self.name()?;
        let else_body = self.block()?;
        let end = else_body.span.end;
        Ok(Stmt {
            kind: StmtKind::Using {
                data: Box::new(Using {
                    name,
                    value,
                    body,
                    error,
                    else_body,
                }),
            },
            span: Span::new(start, end),
        })
    }
    fn statement_inner(&mut self) -> Result<Stmt, Diagnostic> {
        let start = self.current().span.start;
        if self.eat(K::Using) {
            return self.using_statement(start);
        }
        if self.eat(K::Match) {
            let value = self.expression(0)?;
            self.expect(K::LeftBrace)?;
            let mut arms = Vec::new();
            while !self.at(K::RightBrace) {
                let start = self.current().span.start;
                let first = self.name()?;
                let (enum_name, qualifier) = if self.eat(K::Dot) {
                    (self.name()?, Some(first))
                } else {
                    (first, None)
                };
                self.expect(K::DoubleColon)?;
                let variant = self.name()?;
                let mut fields = Vec::new();
                if self.eat(K::LeftBrace) {
                    while !self.at(K::RightBrace) {
                        let name = self.name()?;
                        self.expect(K::Colon)?;
                        let binding = self.name()?;
                        fields.push(PatternField { name, binding });
                        if !self.eat(K::Comma) {
                            break;
                        }
                    }
                    self.expect(K::RightBrace)?;
                }
                self.expect(K::FatArrow)?;
                let body = self.block()?;
                let end = body.span.end;
                arms.push(MatchArm {
                    pattern: VariantPattern {
                        enum_name,
                        qualifier,
                        variant,
                        fields,
                    },
                    body,
                    span: Span::new(start, end),
                });
                self.eat(K::Comma);
            }
            let end = self.expect(K::RightBrace)?.span.end;
            return Ok(Stmt {
                kind: StmtKind::Match { value, arms },
                span: Span::new(start, end),
            });
        }
        if self.eat(K::If) {
            let condition = self.expression(0)?;
            let then_branch = self.block()?;
            let else_branch = if self.eat(K::Else) {
                if !self.at(K::If) && !self.at(K::LeftBrace) {
                    return Err(Diagnostic::new(
                        "E0106",
                        "expected if or block after else",
                        self.current().span,
                    ));
                }
                Some(Box::new(self.statement()?))
            } else {
                None
            };
            let end = else_branch
                .as_ref()
                .map_or(then_branch.span.end, |s| s.span.end);
            return Ok(Stmt {
                kind: StmtKind::If {
                    condition,
                    then_branch,
                    else_branch,
                },
                span: Span::new(start, end),
            });
        }
        if self.eat(K::For) {
            let name = self.name()?;
            self.expect(K::In)?;
            let collection = self.expression(0)?;
            let body = self.block()?;
            let end = body.span.end;
            return Ok(Stmt {
                kind: StmtKind::For {
                    name,
                    collection,
                    body,
                },
                span: Span::new(start, end),
            });
        }
        if self.eat(K::While) {
            let condition = self.expression(0)?;
            let body = self.block()?;
            let end = body.span.end;
            return Ok(Stmt {
                kind: StmtKind::While { condition, body },
                span: Span::new(start, end),
            });
        }
        if self.at(K::LeftBrace) {
            let body = self.block()?;
            return Ok(Stmt {
                span: body.span,
                kind: StmtKind::Block { body },
            });
        }
        let kind = if self.at(K::Let) || self.at(K::Var) {
            let mutable = self.bump().kind == K::Var;
            let name = self.name()?;
            let annotation = if self.eat(K::Colon) {
                Some(self.ty()?)
            } else {
                None
            };
            self.expect(K::Equal)?;
            StmtKind::Binding {
                name,
                mutable,
                annotation,
                value: self.expression(0)?,
            }
        } else if self.eat(K::Break) {
            StmtKind::Break
        } else if self.eat(K::Continue) {
            StmtKind::Continue
        } else if self.eat(K::Return) {
            let value = if self.at(K::Semicolon) {
                None
            } else {
                Some(self.expression(0)?)
            };
            StmtKind::Return { value }
        } else {
            let value = self.expression(0)?;
            if self.eat(K::Equal) {
                let mut target = value;
                let mut path = Vec::new();
                loop {
                    target = match target.kind {
                        ExprKind::Index { collection, index } => {
                            path.push(Projection::Index { index: *index });
                            *collection
                        }
                        ExprKind::Field { record, name } => {
                            path.push(Projection::Field { name });
                            *record
                        }
                        _ => break,
                    };
                }
                let ExprKind::Name { name } = target.kind else {
                    return Err(Diagnostic::new(
                        "E0109",
                        "assignment target must be a binding or indexed binding",
                        target.span,
                    ));
                };
                path.reverse();
                StmtKind::Assign {
                    name,
                    path,
                    value: self.expression(0)?,
                }
            } else {
                StmtKind::Expression { value }
            }
        };
        let end = self.expect(K::Semicolon)?.span.end;
        Ok(Stmt {
            kind,
            span: Span::new(start, end),
        })
    }
    fn expression(&mut self, min: u8) -> Result<Expr, Diagnostic> {
        if self.depth >= 128 {
            return Err(Diagnostic::new(
                "E0102",
                "expression nesting exceeds prototype limit (128)",
                self.current().span,
            ));
        }
        self.depth += 1;
        let result = self.expression_inner(min);
        self.depth -= 1;
        result
    }
    fn expression_inner(&mut self, min: u8) -> Result<Expr, Diagnostic> {
        let token = self.bump();
        let kind = match token.kind {
            K::Fn => return self.function_reference(token.span.start, min),
            K::Integer => ExprKind::Int {
                value: self.source[token.span.start..token.span.end]
                    .parse()
                    .map_err(|_| {
                        Diagnostic::new("E0103", "integer literal exceeds Int range", token.span)
                    })?,
            },
            K::String => ExprKind::Text {
                value: serde_json::from_str(&self.source[token.span.start..token.span.end])
                    .map_err(|e| Diagnostic::new("E0003", e.to_string(), token.span))?,
            },
            K::True | K::False => ExprKind::Bool {
                value: token.kind == K::True,
            },
            K::LeftBracket => {
                let mut elements = Vec::new();
                while !self.at(K::RightBracket) {
                    elements.push(self.expression(0)?);
                    if !self.eat(K::Comma) {
                        break;
                    }
                }
                let end = self.expect(K::RightBracket)?.span.end;
                let list = node(
                    ExprKind::List { elements },
                    Span::new(token.span.start, end),
                )?;
                return self.postfix(list, min);
            }
            K::Identifier => {
                let name = Name {
                    text: self.source[token.span.start..token.span.end].into(),
                    span: token.span,
                };
                if self.at(K::LeftParen) || self.at(K::DoubleColon) {
                    let invocation = self.named_invocation(name, None, token.span.start)?;
                    return self.postfix(invocation, min);
                }
                ExprKind::Name { name }
            }
            K::Minus | K::Bang => {
                let operand = self.expression(6)?;
                ExprKind::Unary {
                    op: if token.kind == K::Minus {
                        UnaryOp::Negate
                    } else {
                        UnaryOp::Not
                    },
                    operand: Box::new(operand),
                }
            }
            K::LeftParen => {
                let mut inner = self.expression(0)?;
                inner.span = Span::new(token.span.start, self.expect(K::RightParen)?.span.end);
                return self.postfix(inner, min);
            }
            _ => {
                return Err(Diagnostic::new(
                    "E0104",
                    format!("expected expression, found {:?}", token.kind),
                    token.span,
                ));
            }
        };
        let end = match &kind {
            ExprKind::Unary { operand, .. } => operand.span.end,
            _ => token.span.end,
        };
        let expr = node(kind, Span::new(token.span.start, end))?;
        self.postfix(expr, min)
    }
    fn function_reference(&mut self, start: usize, min: u8) -> Result<Expr, Diagnostic> {
        if self.at(K::LeftBracket) {
            return self.closure(start, min);
        }
        let first = self.name()?;
        let (callee, qualifier) = if self.eat(K::Dot) {
            (self.name()?, Some(first))
        } else {
            (first, None)
        };
        let type_arguments = if self.eat(K::DoubleColon) {
            self.type_arguments(0)?
        } else {
            Vec::new()
        };
        let end = self.tokens[self.index - 1].span.end;
        let reference = node(
            ExprKind::FunctionReference {
                callee,
                qualifier,
                type_arguments,
            },
            Span::new(start, end),
        )?;
        self.postfix(reference, min)
    }
    fn closure(&mut self, start: usize, min: u8) -> Result<Expr, Diagnostic> {
        self.expect(K::LeftBracket)?;
        let mut captures = Vec::new();
        while !self.at(K::RightBracket) {
            if captures.len() >= 32 {
                return Err(Diagnostic::new(
                    "E0294",
                    "closure exceeds 32 captures",
                    self.current().span,
                ));
            }
            captures.push(self.name()?);
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.expect(K::RightBracket)?;
        self.expect(K::LeftParen)?;
        let mut params = Vec::new();
        while !self.at(K::RightParen) {
            if params.len() >= 32 {
                return Err(Diagnostic::new(
                    "E0294",
                    "closure exceeds 32 parameters",
                    self.current().span,
                ));
            }
            let name = self.name()?;
            self.expect(K::Colon)?;
            params.push(Param {
                name,
                ty: self.ty()?,
            });
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.expect(K::RightParen)?;
        let result = if self.eat(K::Arrow) {
            self.ty()?
        } else {
            Type::Unit
        };
        let body = self.block()?;
        let end = body.span.end;
        let expression = node(
            ExprKind::Closure {
                data: Box::new(Closure {
                    keyword: Span::new(start, start + 2),
                    captures,
                    params,
                    result,
                    body,
                }),
            },
            Span::new(start, end),
        )?;
        self.postfix(expression, min)
    }
    fn named_invocation(
        &mut self,
        name: Name,
        qualifier: Option<Name>,
        start: usize,
    ) -> Result<Expr, Diagnostic> {
        let mut type_arguments = Vec::new();
        if self.eat(K::DoubleColon) {
            if self.at(K::Less) {
                type_arguments = self.type_arguments(0)?;
                if !self.eat(K::DoubleColon) {
                    return self.call(name, qualifier, start, type_arguments);
                }
            }
            let variant = self.name()?;
            self.variant(name, qualifier, variant, start, type_arguments)
        } else {
            self.call(name, qualifier, start, type_arguments)
        }
    }
    fn variant(
        &mut self,
        enum_name: Name,
        qualifier: Option<Name>,
        variant: Name,
        start: usize,
        type_arguments: Vec<Type>,
    ) -> Result<Expr, Diagnostic> {
        self.expect(K::LeftParen)?;
        let mut fields = Vec::new();
        while !self.at(K::RightParen) {
            let name = self.name()?;
            self.expect(K::Colon)?;
            fields.push(FieldInitializer {
                name,
                value: self.expression(0)?,
            });
            if !self.eat(K::Comma) {
                break;
            }
        }
        let end = self.expect(K::RightParen)?.span.end;
        node(
            ExprKind::Variant {
                enum_name,
                qualifier,
                type_arguments,
                variant,
                fields,
            },
            Span::new(start, end),
        )
    }
    fn call(
        &mut self,
        callee: Name,
        qualifier: Option<Name>,
        start: usize,
        type_arguments: Vec<Type>,
    ) -> Result<Expr, Diagnostic> {
        self.expect(K::LeftParen)?;
        let named = self.at(K::Identifier)
            && self
                .tokens
                .get(self.index + 1)
                .is_some_and(|t| t.kind == K::Colon);
        let kind = if named {
            let mut fields = Vec::new();
            while !self.at(K::RightParen) {
                let name = self.name()?;
                self.expect(K::Colon)?;
                fields.push(FieldInitializer {
                    name,
                    value: self.expression(0)?,
                });
                if !self.eat(K::Comma) {
                    break;
                }
            }
            ExprKind::Construct {
                callee,
                qualifier,
                type_arguments,
                fields,
            }
        } else {
            let mut arguments = Vec::new();
            if !self.at(K::RightParen) {
                loop {
                    arguments.push(self.expression(0)?);
                    if !self.eat(K::Comma) {
                        break;
                    }
                }
            }
            ExprKind::Call {
                callee,
                qualifier,
                type_arguments,
                arguments,
            }
        };
        let end = self.expect(K::RightParen)?.span.end;
        node(kind, Span::new(start, end))
    }
    fn postfix(&mut self, mut expr: Expr, min: u8) -> Result<Expr, Diagnostic> {
        loop {
            if self.at(K::Question) {
                let operator = self.bump().span;
                let span = Span::new(expr.span.start, operator.end);
                expr = node(
                    ExprKind::Propagate {
                        operand: Box::new(expr),
                        operator,
                    },
                    span,
                )?;
            } else if self.eat(K::LeftBracket) {
                let index = self.expression(0)?;
                let end = self.expect(K::RightBracket)?.span.end;
                let start = expr.span.start;
                expr = node(
                    ExprKind::Index {
                        collection: Box::new(expr),
                        index: Box::new(index),
                    },
                    Span::new(start, end),
                )?;
            } else if self.eat(K::Dot) {
                let name = self.name()?;
                let start = expr.span.start;
                if self.at(K::DoubleColon) || self.at(K::LeftParen) {
                    let ExprKind::Name { name: qualifier } = expr.kind else {
                        return Err(Diagnostic::new(
                            "E0110",
                            "invocation requires a named declaration or module alias",
                            name.span,
                        ));
                    };
                    expr = self.named_invocation(name, Some(qualifier), start)?;
                } else {
                    let end = name.span.end;
                    expr = node(
                        ExprKind::Field {
                            record: Box::new(expr),
                            name,
                        },
                        Span::new(start, end),
                    )?;
                }
            } else {
                break;
            }
        }
        self.binary_tail(expr, min)
    }
    fn binary_tail(&mut self, mut left: Expr, min: u8) -> Result<Expr, Diagnostic> {
        loop {
            let (op, precedence) = match self.current().kind {
                K::OrOr => (BinaryOp::Or, 0),
                K::AndAnd => (BinaryOp::And, 1),
                K::EqualEqual => (BinaryOp::Equal, 2),
                K::BangEqual => (BinaryOp::NotEqual, 2),
                K::Less => (BinaryOp::Less, 3),
                K::LessEqual => (BinaryOp::LessEqual, 3),
                K::Greater => (BinaryOp::Greater, 3),
                K::GreaterEqual => (BinaryOp::GreaterEqual, 3),
                K::Plus => (BinaryOp::Add, 4),
                K::Minus => (BinaryOp::Subtract, 4),
                K::Star => (BinaryOp::Multiply, 5),
                K::Slash => (BinaryOp::Divide, 5),
                K::Percent => (BinaryOp::Remainder, 5),
                _ => break,
            };
            if precedence < min {
                break;
            }
            self.bump();
            let right = self.expression(precedence + 1)?;
            let span = Span::new(left.span.start, right.span.end);
            left = node(
                ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            )?;
        }
        Ok(left)
    }
}
