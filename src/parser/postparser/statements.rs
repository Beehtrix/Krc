use super::super::cfg::parser::TreeNode;
use super::super::cfg::structs::NTerm;
use super::super::parser_token::{Keyword, ParserTokenKind, Particle};
use super::chains::{Arg, arguments, call, chain, chain_steps, step, step_list};
use super::expressions::{expression, not};
use super::post_parse_error::{PostParseError, PostParseErrorKind};
use super::postparser::{branch, name, span};
use super::structs::{Declare, Expr, ExprKind, For, If, Init, Statement, StatementKind, While};
use super::types::type_spec;

/// Block → { Statements }
/// Statements → Statements Statement | ε
pub(super) fn block(node: &TreeNode) -> Result<Vec<Statement>, PostParseError> {
    let [_, statements, _] = branch(node).1 else {
        unreachable!()
    };
    statement_list(statements)
}

fn statement_list(node: &TreeNode) -> Result<Vec<Statement>, PostParseError> {
    match branch(node).1 {
        [] => Ok(Vec::new()),
        [before, last] => {
            let mut statements = statement_list(before)?;
            statements.push(statement(last)?);
            Ok(statements)
        }
        _ => unreachable!(),
    }
}

/// Statement → VariableDeclaration | Chain OptionalDot | IfStatement | WhileLoop | ForLoop
///           | 그만해요 OptionalDot | 넘어가요 OptionalDot
pub(super) fn statement(node: &TreeNode) -> Result<Statement, PostParseError> {
    let kind = match branch(node).1 {
        [TreeNode::Leaf(word), _] => match word.kind {
            ParserTokenKind::Keyword(Keyword::Stop) => StatementKind::Break,
            ParserTokenKind::Keyword(Keyword::Skip) => StatementKind::Continue,
            _ => unreachable!(),
        },
        [inner, _] => chain(inner)?,
        [inner] => match branch(inner).0 {
            NTerm::VariableDeclaration => variable_declaration(inner)?,
            NTerm::IfStatement => if_statement(inner)?,
            NTerm::WhileLoop => while_loop(inner)?,
            NTerm::ForLoop => for_loop(inner)?,
            NTerm::PlaceAssignment => place_assignment(inner)?,
            _ => unreachable!("{node:?}"),
        },
        _ => unreachable!(),
    };
    Ok(Statement {
        kind,
        span: span(node),
    })
}

/// VariableDeclaration → [고정된] Name 는 DeclarationValue 이에요 OptionalDot
/// DeclarationValue → Operand | TypeSpec | Steps ValueStep 값 | ValueStep 값
/// ValueStep → Arguments VERB-ㄴ | VERB-ㄴ, a chain whose last verb gives the value
fn variable_declaration(node: &TreeNode) -> Result<StatementKind, PostParseError> {
    let children = branch(node).1;
    let constant = children.len() == 6;
    let [variable, _, declared, _, _] = &children[children.len() - 5..] else {
        unreachable!()
    };
    let name = name(variable);
    let value = match branch(declared).1 {
        [inner] if branch(inner).0 == NTerm::TypeSpec => {
            if constant {
                return Err(PostParseError::new(
                    PostParseErrorKind::ConstantWithoutValue(name),
                    span(node),
                ));
            }
            return Ok(StatementKind::Declare(Declare {
                name,
                ty: type_spec(inner)?,
            }));
        }
        _ => declaration_value(declared)?,
    };
    Ok(StatementKind::Init(Init {
        name,
        value,
        constant,
    }))
}

/// IfStatement → 만약 Condition Block | 만약 Condition Block 아니면 Block
///             | 만약 Condition Block 아니면 IfStatement
/// Condition → Expression 면 | Expression 이 아니면
fn if_statement(node: &TreeNode) -> Result<StatementKind, PostParseError> {
    let (condition, then, otherwise) = match branch(node).1 {
        [_, condition, then] => (condition, then, None),
        [_, condition, then, _, otherwise] => (condition, then, Some(otherwise)),
        _ => unreachable!(),
    };
    let condition = match branch(condition).1 {
        [expr, _] => expression(expr)?,
        [expr, _, _] => not(expression(expr)?),
        _ => unreachable!(),
    };
    let otherwise = match otherwise {
        None => None,
        Some(otherwise) => Some(match branch(otherwise).0 {
            NTerm::Block => block(otherwise)?,
            _ => vec![Statement {
                kind: if_statement(otherwise)?,
                span: span(otherwise),
            }],
        }),
    };
    Ok(StatementKind::If(If {
        condition,
        then: block(then)?,
        otherwise,
    }))
}

/// WhileLoop → Expression 인 동안 Block | Expression 이 아닌 동안 Block
fn while_loop(node: &TreeNode) -> Result<StatementKind, PostParseError> {
    let (condition, body) = match branch(node).1 {
        [expr, _, _, body] => (expression(expr)?, body),
        [expr, _, _, _, body] => (not(expression(expr)?), body),
        _ => unreachable!(),
    };
    Ok(StatementKind::While(While {
        condition,
        body: block(body)?,
    }))
}

/// DeclarationValue → Operand | Steps ValueStep 값 | ValueStep 값: the value of a declaration or of
/// a `PlaceAssignment`. A `TypeSpec` declares without a value: its callers handle it first
fn declaration_value(declared: &TreeNode) -> Result<Expr, PostParseError> {
    match branch(declared).1 {
        [operand] => expression(operand),
        [steps, last, _] => {
            let previous = chain_steps(step_list(steps)?)?;
            let (args, last_verb, last_span) = step(last)?;
            call(last_verb.unwrap(), previous, args, last_span)
        }
        [last, _] => {
            let (args, last_verb, last_span) = step(last)?;
            call(last_verb.unwrap(), None, args, last_span)
        }
        _ => unreachable!(),
    }
}

/// PlaceAssignment → Place 는 DeclarationValue 이에요 OptionalDot: `[위치]는 20이에요`
fn place_assignment(node: &TreeNode) -> Result<StatementKind, PostParseError> {
    let [place, _, declared, _, _] = branch(node).1 else {
        unreachable!()
    };
    // `[위치]는 정수예요`: a type is no value to write at an address
    if let [inner] = branch(declared).1
        && branch(inner).0 == NTerm::TypeSpec
    {
        return Err(PostParseError::new(
            PostParseErrorKind::PlaceWithoutValue,
            span(declared),
        ));
    }
    let expr = declaration_value(declared)?;

    let target_loca = match branch(place).1 {
        // `[위치]는`: the value at the address 위치
        [_, address, _] => Expr {
            span: span(place),
            kind: ExprKind::DeRed(Box::new(expression(address)?)),
        },
        // `가[2]는`: the element 2 of 가
        [base, _, index, _] => Expr {
            span: span(place),
            kind: ExprKind::Index {
                base: Box::new(expression(base)?),
                index: Box::new(expression(index)?),
            },
        },
        _ => unreachable!(),
    };

    Ok(StatementKind::Store {
        place: target_loca,
        value: expr,
    })
}

/// ForLoop → Arguments 세면서 Block: `수를 1부터 끝까지`, or `정수 수를 …` to declare 수
/// An argument that is none of them, or one of them twice, is the error; a missing one makes
/// all the arguments the error
fn for_loop(node: &TreeNode) -> Result<StatementKind, PostParseError> {
    let [args, _, body] = branch(node).1 else {
        unreachable!()
    };
    let error = |span| PostParseError::new(PostParseErrorKind::CountArguments, span);
    let mut variable = None;
    let mut from = None;
    let mut until = None;
    for (arg, arg_span) in arguments(args)? {
        match arg {
            Arg::Declared(ty, name) if variable.is_none() => variable = Some((name, Some(ty))),
            Arg::Value(
                Expr {
                    kind: ExprKind::Name(name),
                    ..
                },
                Particle::Object,
            ) if variable.is_none() => variable = Some((name, None)),
            Arg::Value(value, Particle::From) if from.is_none() => from = Some(value),
            Arg::Value(value, Particle::Until) if until.is_none() => until = Some(value),
            _ => return Err(error(arg_span)),
        }
    }
    let (Some((variable, ty)), Some(from), Some(until)) = (variable, from, until) else {
        return Err(error(span(args)));
    };
    Ok(StatementKind::For(For {
        variable,
        ty,
        from,
        until,
        body: block(body)?,
    }))
}
