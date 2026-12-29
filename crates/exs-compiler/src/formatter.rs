//! Canonical source rendering for parsed ExS modules.

use crate::SourceInput;
use crate::ast::{
    AssignmentTarget, BinaryOperator, Block, ConstDeclaration, ElseBranch, EnumDeclaration,
    Expression, FunctionDeclaration, Identifier, ImplDeclaration, Module, ObjectProperty,
    Parameter, Statement, TestDeclaration, TraitDeclaration, TraitMethodDeclaration,
    TypeAnnotation, TypeDeclaration, UnaryOperator, Visibility,
};
use crate::diagnostic::{CompileDiagnostics, SourceSpan};
use crate::formatter_trivia::{Trivia, TriviaKind};

/// Formats one lexically and syntactically valid ExS source unit.
pub(super) fn format<'a>(source: SourceInput<'a>) -> Result<String, CompileDiagnostics<'a>> {
    let lexed = crate::lexer::lex(source);
    let mut diagnostics = lexed.diagnostics;
    let module = match crate::parser::parse(source.source_id, lexed.tokens, false) {
        Ok(module) => module,
        Err(parser_diagnostics) => {
            diagnostics.extend(parser_diagnostics);
            diagnostics.sort_by_span();
            return Err(diagnostics);
        }
    };
    if !diagnostics.is_empty() {
        diagnostics.sort_by_span();
        return Err(diagnostics);
    }
    Ok(Formatter::new(source.text).module(&module))
}

/// Stateful canonical ExS source writer.
struct Formatter {
    /// Generated source text.
    output: String,
    /// Current indentation level in four-space units.
    indentation: usize,
    /// Comments and blank source lines waiting to be replayed.
    trivia: Vec<Trivia>,
    /// Index of the next unrendered trivia item.
    trivia_index: usize,
}

impl Formatter {
    /// Creates an empty canonical source writer.
    fn new(source: &str) -> Self {
        Self {
            output: String::new(),
            indentation: 0,
            trivia: crate::formatter_trivia::collect(source),
            trivia_index: 0,
        }
    }

    /// Renders one complete parsed source module.
    fn module(mut self, module: &Module<'_>) -> String {
        for import in &module.imports {
            self.trivia_before(import.span.start_byte as usize);
            self.line(&format!(
                "import {}{};",
                quote_string(&import.path),
                import
                    .alias
                    .as_ref()
                    .map_or_else(String::new, |alias| format!(" as {}", alias.name))
            ));
        }
        for declaration in &module.uses {
            self.trivia_before(declaration.span.start_byte as usize);
            let items = declaration
                .items
                .iter()
                .map(|item| {
                    item.alias.as_ref().map_or_else(
                        || item.name.name.clone(),
                        |alias| format!("{} as {}", item.name.name, alias.name),
                    )
                })
                .collect::<Vec<_>>();
            let suffix = if items.len() == 1 {
                items[0].clone()
            } else {
                format!("{{{}}}", items.join(", "))
            };
            if declaration.namespace.name.is_empty() {
                self.line(&format!("use {suffix};"));
            } else {
                self.line(&format!("use {}::{suffix};", declaration.namespace.name));
            }
        }
        let has_prelude = !module.imports.is_empty() || !module.uses.is_empty();
        let declarations = module
            .constants
            .iter()
            .map(Declaration::Const)
            .chain(module.types.iter().map(Declaration::Type))
            .chain(module.enums.iter().map(Declaration::Enum))
            .chain(module.traits.iter().map(Declaration::Trait))
            .chain(module.implementations.iter().map(Declaration::Impl))
            .chain(module.functions.iter().map(Declaration::Function))
            .chain(module.tests.iter().map(Declaration::Test))
            .collect::<Vec<_>>();
        // Declarations keep their source order, so comments stay with their declaration.
        let mut declarations = declarations;
        declarations.sort_by_key(|declaration| declaration.span().start_byte);
        for (index, declaration) in declarations.iter().enumerate() {
            let declaration_start = declaration.span().start_byte as usize;
            // Consecutive constants form one group without blank lines.
            let grouped = index > 0
                && matches!(declaration, Declaration::Const(_))
                && matches!(declarations[index - 1], Declaration::Const(_));
            let needs_separator = ((has_prelude && index == 0) || index > 0) && !grouped;
            let has_documentation = self.has_documentation_before(declaration_start);
            if has_documentation {
                if needs_separator {
                    self.blank_line();
                }
                self.trivia_before_without_blank_lines(declaration_start);
            } else {
                self.trivia_before(declaration_start);
            }
            if needs_separator && !has_documentation {
                self.blank_line();
            }
            match declaration {
                Declaration::Const(declaration) => self.line(&format!(
                    "{}const {} = {};",
                    prefix(declaration.visibility),
                    declaration.name.name,
                    render_expression(&declaration.value)
                )),
                Declaration::Type(declaration) => self.type_declaration(declaration),
                Declaration::Enum(declaration) => self.enum_declaration(declaration),
                Declaration::Trait(declaration) => self.trait_declaration(declaration),
                Declaration::Impl(declaration) => self.implementation(declaration),
                Declaration::Function(declaration) => self.function(declaration),
                Declaration::Test(declaration) => self.test_declaration(declaration),
            }
        }
        self.trivia_before(usize::MAX);
        if !self.output.is_empty() && !self.output.ends_with('\n') {
            self.output.push('\n');
        }
        self.output
    }

    /// Renders one nominal enum declaration.
    fn enum_declaration(&mut self, declaration: &EnumDeclaration<'_>) {
        if declaration.variants.is_empty() {
            self.line(&format!(
                "{}enum {} {{}}",
                prefix(declaration.visibility),
                declaration.name.name
            ));
            return;
        }
        self.line(&format!(
            "{}enum {} {{",
            prefix(declaration.visibility),
            declaration.name.name
        ));
        self.indentation += 1;
        for variant in &declaration.variants {
            self.trivia_before(variant.span.start_byte as usize);
            let fields = variant
                .fields
                .iter()
                .map(|field| {
                    field.type_annotation.as_ref().map_or_else(
                        || field.name.name.clone(),
                        |annotation| {
                            format!("{}: {}", field.name.name, type_annotation(annotation))
                        },
                    )
                })
                .collect::<Vec<_>>();
            let suffix = if fields.is_empty() {
                String::new()
            } else {
                format!("({})", fields.join(", "))
            };
            self.line(&format!("{}{},", variant.name.name, suffix));
        }
        self.trivia_before(closing_brace_offset(declaration.span));
        self.indentation -= 1;
        self.line("}");
    }

    /// Renders one nominal type declaration.
    fn type_declaration(&mut self, declaration: &TypeDeclaration<'_>) {
        if declaration.fields.is_empty() {
            self.line(&format!(
                "{}type {} {{}}",
                prefix(declaration.visibility),
                declaration.name.name
            ));
            return;
        }
        self.line(&format!(
            "{}type {} {{",
            prefix(declaration.visibility),
            declaration.name.name
        ));
        self.indentation += 1;
        for field in &declaration.fields {
            self.trivia_before(field.span.start_byte as usize);
            let annotation = field
                .type_annotation
                .as_ref()
                .map_or_else(String::new, |value| format!(": {}", type_annotation(value)));
            self.line(&format!("{}{},", field.name.name, annotation));
        }
        self.trivia_before(closing_brace_offset(declaration.span));
        self.indentation -= 1;
        self.line("}");
    }

    /// Renders one trait declaration.
    fn trait_declaration(&mut self, declaration: &TraitDeclaration<'_>) {
        self.line(&format!(
            "{}trait {} {{",
            prefix(declaration.visibility),
            declaration.name.name
        ));
        self.indentation += 1;
        for (index, method) in declaration.methods.iter().enumerate() {
            self.trivia_before(method.span.start_byte as usize);
            if index > 0 {
                self.blank_line();
            }
            self.trait_method(method);
        }
        self.trivia_before(closing_brace_offset(declaration.span));
        self.indentation -= 1;
        self.line("}");
    }

    /// Renders one trait signature or default method body.
    fn trait_method(&mut self, declaration: &TraitMethodDeclaration<'_>) {
        let header = function_header(
            &declaration.name,
            &declaration.parameters,
            declaration.return_type.as_ref(),
        );
        if let Some(body) = &declaration.body {
            self.block_after(&header, body);
        } else {
            self.line(&format!("{header};"));
        }
    }

    /// Renders one implementation declaration.
    fn implementation(&mut self, declaration: &ImplDeclaration<'_>) {
        let header = declaration.trait_name.as_ref().map_or_else(
            || format!("impl {}", declaration.type_name.name),
            |trait_name| {
                format!(
                    "impl {} for {}",
                    trait_name.name, declaration.type_name.name
                )
            },
        );
        self.line(&format!("{header} {{"));
        self.indentation += 1;
        for (index, method) in declaration.methods.iter().enumerate() {
            self.trivia_before(method.span.start_byte as usize);
            if index > 0 {
                self.blank_line();
            }
            self.function(method);
        }
        self.trivia_before(closing_brace_offset(declaration.span));
        self.indentation -= 1;
        self.line("}");
    }

    /// Renders one direct function declaration.
    fn function(&mut self, declaration: &FunctionDeclaration<'_>) {
        let header = function_header(
            &declaration.name,
            &declaration.parameters,
            declaration.return_type.as_ref(),
        );
        self.block_after(
            &format!("{}{header}", prefix(declaration.visibility)),
            &declaration.body,
        );
    }

    /// Renders one named source test declaration.
    fn test_declaration(&mut self, declaration: &TestDeclaration<'_>) {
        self.block_after(
            &format!("test {:?}", declaration.description),
            &declaration.body,
        );
    }

    /// Renders one block after its already formatted opening header.
    fn block_after(&mut self, header: &str, block: &Block<'_>) {
        if self.is_blank_only_block(block) {
            self.discard_trivia_before(closing_brace_offset(block.span));
            self.line(&format!("{header} {{}}"));
            return;
        }
        self.line(&format!("{header} {{"));
        self.indentation += 1;
        self.block_contents(block);
        self.indentation -= 1;
        self.line("}");
    }

    /// Renders one executable statement.
    fn statement(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::Let {
                name,
                type_annotation,
                value,
                ..
            } => self.line(&format!(
                "let {} = {};",
                render_binding(name, type_annotation.as_ref()),
                render_expression(value)
            )),
            Statement::Assign { target, value, .. } => self.line(&format!(
                "{} = {};",
                assignment_target(target),
                render_expression(value)
            )),
            Statement::Return { value, .. } => self.line(&value.as_ref().map_or_else(
                || "ret;".to_owned(),
                |value| format!("ret {};", render_expression(value)),
            )),
            Statement::Block { block, .. } => self.standalone_block(block),
            Statement::If {
                condition,
                then_block,
                else_branch,
                ..
            } => {
                self.block_after(&format!("if {}", render_expression(condition)), then_block);
                if let Some(else_branch) = else_branch {
                    self.else_branch(else_branch);
                }
            }
            Statement::While {
                condition, body, ..
            } => self.block_after(&format!("while {}", render_expression(condition)), body),
            Statement::For {
                binding,
                type_annotation,
                iterable,
                body,
                ..
            } => self.block_after(
                &format!(
                    "for {} in {}",
                    render_binding(binding, type_annotation.as_ref()),
                    render_expression(iterable)
                ),
                body,
            ),
            Statement::Break { .. } => self.line("break;"),
            Statement::Continue { .. } => self.line("continue;"),
            Statement::Expression {
                expression: value, ..
            } => self.line(&format!("{};", render_expression(value))),
        }
    }

    /// Renders a standalone lexical block.
    fn standalone_block(&mut self, block: &Block<'_>) {
        if self.is_blank_only_block(block) {
            self.discard_trivia_before(closing_brace_offset(block.span));
            self.line("{}");
            return;
        }
        self.line("{");
        self.indentation += 1;
        self.block_contents(block);
        self.indentation -= 1;
        self.line("}");
    }

    /// Renders a conditional statement's false path.
    fn else_branch(&mut self, branch: &ElseBranch<'_>) {
        match branch {
            ElseBranch::Block(block) => {
                self.trivia_before(block.span.start_byte as usize);
                if self.is_blank_only_block(block) {
                    self.discard_trivia_before(closing_brace_offset(block.span));
                    self.line("else {}");
                    return;
                }
                self.line("else {");
                self.indentation += 1;
                self.block_contents(block);
                self.indentation -= 1;
                self.line("}");
            }
            ElseBranch::If(statement) => self.else_if_statement(statement),
        }
    }

    /// Renders one nested conditional using the `else if` spelling.
    fn else_if_statement(&mut self, statement: &Statement<'_>) {
        let Statement::If {
            condition,
            then_block,
            else_branch,
            ..
        } = statement
        else {
            unreachable!("an ElseBranch::If must contain a conditional statement");
        };
        self.block_after(
            &format!("else if {}", render_expression(condition)),
            then_block,
        );
        if let Some(else_branch) = else_branch {
            self.else_branch(else_branch);
        }
    }

    /// Renders a block's statements and any trivia contained by its braces.
    fn block_contents(&mut self, block: &Block<'_>) {
        for statement in &block.statements {
            self.trivia_before(statement_span(statement).start_byte as usize);
            self.statement(statement);
        }
        self.trivia_before(closing_brace_offset(block.span));
    }

    /// Reports whether a block contains neither statements nor retained comments.
    fn is_blank_only_block(&self, block: &Block<'_>) -> bool {
        block.statements.is_empty() && !self.has_comment_before(closing_brace_offset(block.span))
    }

    /// Appends one indented line and a trailing line feed.
    fn line(&mut self, text: &str) {
        self.indentation_line(text);
        self.output.push('\n');
    }

    /// Appends an indentation-prefixed line without a trailing line feed.
    fn indentation_line(&mut self, text: &str) {
        for _ in 0..self.indentation {
            self.output.push_str("    ");
        }
        self.output.push_str(text);
    }

    /// Inserts one blank line unless the output already ends in one.
    fn blank_line(&mut self) {
        if !self.output.ends_with("\n\n") {
            self.output.push('\n');
        }
    }

    /// Emits every retained source fragment occurring before one source offset.
    fn trivia_before(&mut self, offset: usize) {
        while self
            .trivia
            .get(self.trivia_index)
            .is_some_and(|item| item.start < offset)
        {
            let kind = self.trivia[self.trivia_index].kind.clone();
            let skip_blank_line = matches!(kind, TriviaKind::BlankLine) && self.output.is_empty();
            self.trivia_index += 1;
            match kind {
                TriviaKind::Comment(comment) | TriviaKind::DocumentationComment(comment) => {
                    self.comment(&comment)
                }
                TriviaKind::BlankLine if !skip_blank_line => self.preserved_blank_line(),
                TriviaKind::BlankLine => {}
            }
        }
    }

    /// Emits retained comments before a documented declaration at an offset.
    ///
    /// Blank source lines before the first documentation comment stay as at most one blank line,
    /// so module and header comments keep their separation; later ones are consumed, so the
    /// documentation stays attached to its declaration.
    fn trivia_before_without_blank_lines(&mut self, offset: usize) {
        let mut documented = false;
        while self
            .trivia
            .get(self.trivia_index)
            .is_some_and(|item| item.start < offset)
        {
            let kind = self.trivia[self.trivia_index].kind.clone();
            self.trivia_index += 1;
            match kind {
                TriviaKind::DocumentationComment(comment) => {
                    documented = true;
                    self.comment(&comment);
                }
                TriviaKind::Comment(comment) => self.comment(&comment),
                TriviaKind::BlankLine if !documented && !self.output.is_empty() => {
                    self.blank_line();
                }
                TriviaKind::BlankLine => {}
            }
        }
    }

    /// Reports whether unrendered trivia before an offset contains a comment.
    fn has_comment_before(&self, offset: usize) -> bool {
        self.trivia[self.trivia_index..]
            .iter()
            .take_while(|item| item.start < offset)
            .any(|item| {
                matches!(
                    item.kind,
                    TriviaKind::Comment(_) | TriviaKind::DocumentationComment(_)
                )
            })
    }

    /// Reports whether pending trivia before an offset contains documentation.
    fn has_documentation_before(&self, offset: usize) -> bool {
        self.trivia[self.trivia_index..]
            .iter()
            .take_while(|item| item.start < offset)
            .any(|item| matches!(item.kind, TriviaKind::DocumentationComment(_)))
    }

    /// Consumes retained trivia before an offset without emitting it.
    fn discard_trivia_before(&mut self, offset: usize) {
        while self
            .trivia
            .get(self.trivia_index)
            .is_some_and(|item| item.start < offset)
        {
            self.trivia_index += 1;
        }
    }

    /// Emits one retained source comment at the active canonical indentation.
    fn comment(&mut self, comment: &str) {
        for line in comment.lines() {
            let line = line.trim();
            let prefix_and_text = ["///", "//!", "//"]
                .into_iter()
                .find_map(|prefix| line.strip_prefix(prefix).map(|text| (prefix, text)));
            if let Some((prefix, text)) = prefix_and_text
                && !text.is_empty()
                && !text.chars().next().is_some_and(char::is_whitespace)
            {
                self.line(&format!("{prefix} {text}"));
            } else {
                self.line(line);
            }
        }
    }

    /// Emits one source-requested blank line without collapsing existing blank runs.
    fn preserved_blank_line(&mut self) {
        if !self.output.ends_with('\n') {
            self.output.push('\n');
        }
        self.output.push('\n');
    }
}

/// A module declaration viewed without allocating a second AST representation.
enum Declaration<'a> {
    /// Module constant.
    Const(&'a ConstDeclaration<'a>),
    /// Nominal object type.
    Type(&'a TypeDeclaration<'a>),
    /// Nominal enum declaration.
    Enum(&'a EnumDeclaration<'a>),
    /// Trait declaration.
    Trait(&'a TraitDeclaration<'a>),
    /// Implementation declaration.
    Impl(&'a ImplDeclaration<'a>),
    /// Direct function declaration.
    Function(&'a FunctionDeclaration<'a>),
    /// Source test declaration.
    Test(&'a TestDeclaration<'a>),
}

impl Declaration<'_> {
    /// Returns the full source span of this top-level declaration.
    fn span(&self) -> SourceSpan<'_> {
        match self {
            Self::Const(declaration) => declaration.span,
            Self::Type(declaration) => declaration.span,
            Self::Enum(declaration) => declaration.span,
            Self::Trait(declaration) => declaration.span,
            Self::Impl(declaration) => declaration.span,
            Self::Function(declaration) => declaration.span,
            Self::Test(declaration) => declaration.span,
        }
    }
}

/// Returns the source position of a block's closing brace.
fn closing_brace_offset(span: SourceSpan<'_>) -> usize {
    span.end_byte.saturating_sub(1) as usize
}

/// Returns the full source span of one parsed statement.
fn statement_span<'source>(statement: &Statement<'source>) -> SourceSpan<'source> {
    match statement {
        Statement::Let { span, .. }
        | Statement::Assign { span, .. }
        | Statement::Return { span, .. }
        | Statement::Block { span, .. }
        | Statement::If { span, .. }
        | Statement::While { span, .. }
        | Statement::For { span, .. }
        | Statement::Break { span, .. }
        | Statement::Continue { span, .. }
        | Statement::Expression { span, .. } => *span,
    }
}

/// Returns the keyword that declares `visibility`, followed by a space, or nothing.
fn prefix(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Public => "",
        Visibility::Private => "private ",
    }
}

/// Renders one direct function header without its body.
fn function_header(
    name: &Identifier<'_>,
    parameters: &[Parameter<'_>],
    return_type: Option<&TypeAnnotation<'_>>,
) -> String {
    let parameters = render_parameters(parameters);
    let return_type = return_type.map_or_else(String::new, |annotation| {
        format!(" -> {}", type_annotation(annotation))
    });
    format!("fn {}({parameters}){return_type}", name.name)
}

/// Renders one local binding name with its optional type annotation.
fn render_binding(name: &Identifier<'_>, annotation: Option<&TypeAnnotation<'_>>) -> String {
    annotation.map_or_else(
        || name.name.clone(),
        |annotation| format!("{}: {}", name.name, type_annotation(annotation)),
    )
}

/// Renders one union type annotation.
fn type_annotation(annotation: &TypeAnnotation<'_>) -> String {
    annotation
        .members
        .iter()
        .map(type_name)
        .collect::<Vec<_>>()
        .join(" | ")
}

/// Renders one recursive source type name.
fn type_name(member: &crate::ast::TypeName<'_>) -> String {
    member.argument.as_deref().map_or_else(
        || member.name.clone(),
        |argument| format!("{}<{}>", member.name, type_annotation(argument)),
    )
}

/// Renders one source assignment target.
fn assignment_target(target: &AssignmentTarget<'_>) -> String {
    match target {
        AssignmentTarget::Variable(identifier) => identifier.name.clone(),
        AssignmentTarget::Index {
            receiver, index, ..
        } => format!(
            "{}[{}]",
            render_expression(receiver),
            render_expression(index)
        ),
        AssignmentTarget::Property {
            receiver, property, ..
        } => format!("{}.{}", render_expression(receiver), property.name),
    }
}

/// Renders one source expression with canonical parentheses where precedence requires them.
pub(crate) fn render_expression(expression: &Expression<'_>) -> String {
    expression_at(expression, 0)
}

/// Renders one expression inside a parent precedence context.
fn expression_at(expression: &Expression<'_>, parent_precedence: u8) -> String {
    let precedence = expression_precedence(expression);
    let value = match expression {
        Expression::Integer(value, _) => value.to_string(),
        Expression::Float(value, _) => {
            if value.fract() == 0.0 {
                format!("{value:.1}")
            } else {
                value.to_string()
            }
        }
        Expression::String(value, _) => quote_string(value),
        Expression::Bytes(value, _) => format!("b{}", quote_string(value)),
        Expression::FormattedString { kind, parts, .. } => formatted_string(*kind, parts),
        Expression::Bool(value, _) => value.to_string(),
        Expression::None(_) => "None".to_owned(),
        Expression::Unit(_) => "Unit".to_owned(),
        Expression::Variable(identifier) => identifier.name.clone(),
        Expression::IsType {
            value,
            type_annotation: annotation,
            ..
        } => {
            format!(
                "{} is {}",
                expression_at(value, precedence),
                type_annotation(annotation)
            )
        }
        Expression::Propagate { value, .. } => format!("{}?", expression_at(value, precedence)),
        Expression::List { elements, .. } => format!("[{}]", expressions(elements)),
        Expression::Object { properties, .. } => format!("{{{}}}", render_properties(properties)),
        Expression::TypedObject {
            type_name,
            properties: values,
            ..
        } => format!("{} {{{}}}", type_name.name, render_properties(values)),
        Expression::Match { value, arms, .. } => format!(
            "match {} {{ {} }}",
            render_expression(value),
            arms.iter()
                .map(|arm| format!(
                    "{} => {}",
                    render_match_pattern(&arm.pattern),
                    match &arm.body {
                        crate::ast::MatchArmBody::Expression(value) => render_expression(value),
                        crate::ast::MatchArmBody::Block(block) => inline_block(block),
                    }
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Expression::Closure {
            parameters, body, ..
        } => match body.statements.as_slice() {
            // An expression body has the span of its returned expression.
            [
                Statement::Return {
                    value: Some(value),
                    span,
                },
            ] if *span == body.span => {
                // An Object body needs parentheses, or it would read as a block body.
                let value = match value {
                    Expression::Object { .. } => format!("({})", render_expression(value)),
                    value => render_expression(value),
                };
                format!("({}) => {value}", render_parameters(parameters))
            }
            _ => format!(
                "({}) => {}",
                render_parameters(parameters),
                inline_block(body)
            ),
        },
        Expression::ParallelStatic { tasks, .. } => format!(
            "par {{ {} }}",
            tasks.iter().map(par_task).collect::<Vec<_>>().join(" ")
        ),
        Expression::ParallelDynamic { functions, .. } => {
            format!("par({})", render_expression(functions))
        }
        Expression::Unary {
            operator, operand, ..
        } => format!(
            "{}{}",
            unary_operator(*operator),
            expression_at(operand, precedence)
        ),
        Expression::Binary {
            operator,
            left,
            right,
            ..
        } => format!(
            "{} {} {}",
            expression_at(left, precedence),
            binary_operator(*operator),
            expression_at(right, precedence + 1)
        ),
        Expression::Call {
            callee, arguments, ..
        } => format!("{}({})", callee.name, expressions(arguments)),
        Expression::HostCall {
            name, arguments, ..
        } => {
            let mut values = vec![render_expression(name)];
            values.extend(arguments.iter().map(render_expression));
            format!("Host::call({})", values.join(", "))
        }
        Expression::HostStream { arguments, .. } => {
            format!("Host::stream({})", expressions(arguments))
        }
        Expression::HostTime {
            operation,
            arguments,
            ..
        } => {
            let name = match operation {
                crate::ast::HostTimeOperation::Now => "now",
                crate::ast::HostTimeOperation::Elapsed => "elapsed",
                crate::ast::HostTimeOperation::InTimezone => "date_time_in_timezone",
                crate::ast::HostTimeOperation::FromComponents => "date_time_from_components",
            };
            format!("Host::{name}({})", expressions(arguments))
        }
        Expression::MethodCall {
            receiver,
            method,
            arguments,
            ..
        } => format!(
            "{}.{}({})",
            expression_at(receiver, precedence),
            method.name,
            expressions(arguments)
        ),
        Expression::StaticMethodCall {
            type_name,
            method,
            arguments,
            ..
        } => format!(
            "{}::{}({})",
            type_name.name,
            method.name,
            expressions(arguments)
        ),
        Expression::Index {
            receiver, index, ..
        } => format!(
            "{}[{}]",
            expression_at(receiver, precedence),
            render_expression(index)
        ),
        Expression::Property {
            receiver, property, ..
        } => format!("{}.{}", expression_at(receiver, precedence), property.name),
    };
    if precedence < parent_precedence {
        format!("({value})")
    } else {
        value
    }
}

/// Renders one formatted string while preserving its delimiter form.
fn formatted_string(
    kind: crate::ast::FormattedStringKind,
    parts: &[crate::ast::FormattedStringPart<'_>],
) -> String {
    let raw = !matches!(kind, crate::ast::FormattedStringKind::Standard);
    let body = parts
        .iter()
        .map(|part| match part {
            crate::ast::FormattedStringPart::Text(value) => {
                let value = value.replace('{', "{{").replace('}', "}}");
                if raw {
                    value
                } else {
                    let quoted = quote_string(&value);
                    quoted[1..quoted.len() - 1].to_owned()
                }
            }
            crate::ast::FormattedStringPart::Expression(expression) => {
                format!("{{{}}}", render_expression(expression))
            }
        })
        .collect::<String>();
    if !raw {
        return format!("f\"{body}\"");
    }
    let mut hash_count = 1_usize;
    while body.contains(&format!("\"{}", "#".repeat(hash_count))) {
        hash_count += 1;
    }
    let hashes = "#".repeat(hash_count);
    let prefix = if matches!(kind, crate::ast::FormattedStringKind::Dedented) {
        "fd"
    } else {
        "f"
    };
    format!("{prefix}{hashes}\"{body}\"{hashes}")
}

/// Renders one enum-variant, literal, or fallback match pattern.
fn render_match_pattern(pattern: &crate::ast::MatchPattern<'_>) -> String {
    match pattern {
        crate::ast::MatchPattern::Variant {
            type_name,
            variant,
            bindings,
            ..
        } if bindings.is_empty() => format!("{}::{}", type_name.name, variant.name),
        crate::ast::MatchPattern::Variant {
            type_name,
            variant,
            bindings,
            ..
        } => format!(
            "{}::{}({})",
            type_name.name,
            variant.name,
            bindings
                .iter()
                .map(|binding| binding.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        crate::ast::MatchPattern::Wildcard(_) => "_".to_owned(),
        crate::ast::MatchPattern::Literal(literal) => render_expression(literal),
    }
}

/// Renders one closure task from the parser's synthesized static parallel representation.
fn par_task(task: &Expression<'_>) -> String {
    if let Expression::Closure { body, .. } = task
        && let [
            Statement::Return {
                value: Some(value), ..
            },
        ] = body.statements.as_slice()
    {
        return format!("{};", render_expression(value));
    }
    format!("{};", render_expression(task))
}

/// Renders a compact block used in a closure expression.
fn inline_block(block: &Block<'_>) -> String {
    let statements = block
        .statements
        .iter()
        .map(|statement| match statement {
            Statement::Let {
                name,
                type_annotation,
                value,
                ..
            } => format!(
                "let {} = {};",
                render_binding(name, type_annotation.as_ref()),
                render_expression(value)
            ),
            Statement::Assign { target, value, .. } => format!(
                "{} = {};",
                assignment_target(target),
                render_expression(value)
            ),
            Statement::Return { value, .. } => value.as_ref().map_or_else(
                || "ret;".to_owned(),
                |value| format!("ret {};", render_expression(value)),
            ),
            Statement::Expression { expression, .. } => {
                format!("{};", render_expression(expression))
            }
            _ => expression_from_statement(statement),
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!("{{ {statements} }}")
}

/// Renders compound closure statements through a temporary canonical statement fragment.
fn expression_from_statement(statement: &Statement<'_>) -> String {
    match statement {
        Statement::If {
            condition,
            then_block,
            else_branch,
            ..
        } => format!(
            "if {} {}{}",
            render_expression(condition),
            inline_block(then_block),
            else_branch
                .as_ref()
                .map_or_else(String::new, inline_else_branch)
        ),
        Statement::While {
            condition, body, ..
        } => format!(
            "while {} {}",
            render_expression(condition),
            inline_block(body)
        ),
        Statement::For {
            binding,
            type_annotation,
            iterable,
            body,
            ..
        } => format!(
            "for {} in {} {}",
            render_binding(binding, type_annotation.as_ref()),
            render_expression(iterable),
            inline_block(body)
        ),
        Statement::Block { block, .. } => inline_block(block),
        Statement::Break { .. } => "break;".to_owned(),
        Statement::Continue { .. } => "continue;".to_owned(),
        Statement::Let { .. }
        | Statement::Assign { .. }
        | Statement::Return { .. }
        | Statement::Expression { .. } => String::new(),
    }
}

/// Renders a conditional false path inside an inline statement block.
fn inline_else_branch(branch: &ElseBranch<'_>) -> String {
    match branch {
        ElseBranch::Block(block) => format!(" else {}", inline_block(block)),
        ElseBranch::If(statement) => format!(" else {}", expression_from_statement(statement)),
    }
}

/// Renders one parameter sequence.
fn render_parameters(parameters: &[Parameter<'_>]) -> String {
    parameters
        .iter()
        .map(|parameter| {
            let rendered = parameter.type_annotation.as_ref().map_or_else(
                || parameter.name.name.clone(),
                |annotation| format!("{}: {}", parameter.name.name, type_annotation(annotation)),
            );
            if parameter.variadic {
                format!("{rendered}...")
            } else {
                rendered
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Renders a comma-separated expression sequence.
fn expressions(expressions: &[Expression<'_>]) -> String {
    expressions
        .iter()
        .map(render_expression)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Renders a comma-separated object property sequence.
fn render_properties(properties: &[ObjectProperty<'_>]) -> String {
    properties
        .iter()
        .map(|property| {
            format!(
                "{}: {}",
                object_key(&property.key),
                render_expression(&property.value)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Renders a property key without turning valid identifiers into quoted strings.
fn object_key(key: &str) -> String {
    if is_identifier(key) {
        key.to_owned()
    } else {
        quote_string(key)
    }
}

/// Renders one canonical escaped source string.
fn quote_string(value: &str) -> String {
    format!("{value:?}")
}

/// Tests whether a property key may use bare identifier syntax.
fn is_identifier(value: &str) -> bool {
    let mut characters = value.chars();
    matches!(characters.next(), Some(character) if character == '_' || character.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
}

/// Returns the binding precedence for one expression.
fn expression_precedence(expression: &Expression<'_>) -> u8 {
    match expression {
        Expression::Binary { operator, .. } => match operator {
            BinaryOperator::Or => 1,
            BinaryOperator::And => 2,
            BinaryOperator::Equal | BinaryOperator::NotEqual => 3,
            BinaryOperator::LessThan
            | BinaryOperator::LessOrEqual
            | BinaryOperator::GreaterThan
            | BinaryOperator::GreaterOrEqual => 4,
            BinaryOperator::Add | BinaryOperator::Subtract => 5,
            BinaryOperator::Multiply | BinaryOperator::Divide | BinaryOperator::Remainder => 6,
        },
        // A closure body extends as far as possible, so a closure needs parentheses wherever
        // an operator, call or method follows or encloses it.
        Expression::Closure { .. } => 0,
        Expression::IsType { .. } => 4,
        Expression::Unary { .. } => 7,
        Expression::Propagate { .. }
        | Expression::Call { .. }
        | Expression::MethodCall { .. }
        | Expression::StaticMethodCall { .. }
        | Expression::Index { .. }
        | Expression::Property { .. } => 8,
        _ => 9,
    }
}

/// Renders one unary operator spelling.
fn unary_operator(operator: UnaryOperator) -> &'static str {
    match operator {
        UnaryOperator::Negate => "-",
        UnaryOperator::Not => "!",
    }
}

/// Renders one binary operator spelling.
fn binary_operator(operator: BinaryOperator) -> &'static str {
    match operator {
        BinaryOperator::Add => "+",
        BinaryOperator::Subtract => "-",
        BinaryOperator::Multiply => "*",
        BinaryOperator::Divide => "/",
        BinaryOperator::Remainder => "%",
        BinaryOperator::Equal => "==",
        BinaryOperator::NotEqual => "!=",
        BinaryOperator::LessThan => "<",
        BinaryOperator::LessOrEqual => "<=",
        BinaryOperator::GreaterThan => ">",
        BinaryOperator::GreaterOrEqual => ">=",
        BinaryOperator::And => "&&",
        BinaryOperator::Or => "||",
    }
}
