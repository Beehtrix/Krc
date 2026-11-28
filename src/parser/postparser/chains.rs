use super::super::cfg::parser::TreeNode;
use super::super::cfg::structs::NTerm;
use super::super::parser_token::{Keyword, ParserTokenKind, Particle};
use super::expressions::expression;
use super::post_parse_error::{PostParseError, PostParseErrorKind};
use super::postparser::{branch, name, span, token, verb};
use super::structs::{Argument, Expr, ExprKind, StatementKind, Type};
use super::types::type_spec;
use crate::lexer::span::Span;

/// An argument before it gets its place in a call: `정수 수를` only declares a loop variable.
/// It goes with its source, particle included (`결과에`)
pub(super) enum Arg {
    Value(Expr, Particle),
    ToType(Type),
    Declared(Type, String),
}

fn to_argument((arg, arg_span): (Arg, Span)) -> Result<Argument, PostParseError> {
    match arg {
        Arg::Value(value, particle) => Ok(Argument::Value { value, particle }),
        Arg::ToType(ty) => Ok(Argument::ToType(ty)),
        Arg::Declared(_, name) => Err(PostParseError::new(
            PostParseErrorKind::DeclaredOutOfCount(name),
            arg_span,
        )),
    }
}

/// Chain → Steps EndStep | EndStep
/// Steps → Step | Steps Step
/// Step → Arguments LinkVerb | LinkVerb, and EndStep the same with EndVerb
/// The result of each step is the first argument of the next one; the end verb makes the
/// statement: 반환해요 a `Return`, any other verb a `Call`
pub(super) fn chain(node: &TreeNode) -> Result<StatementKind, PostParseError> {
    let (steps, end) = match branch(node).1 {
        [steps, end] => (step_list(steps)?, end),
        [end] => (Vec::new(), end),
        _ => unreachable!(),
    };
    let previous = chain_steps(steps)?;
    let (args, end_verb, end_span) = step(end)?;
    match end_verb.as_deref() {
        None => give(previous, args, span(node)),
        Some(_) => Ok(StatementKind::Call(call(
            end_verb.unwrap(),
            previous,
            args,
            end_span,
        )?)),
    }
}

/// The calls of the `-아/어서` steps, each one the first argument of the next: the last one,
/// `None` without steps
pub(super) fn chain_steps(steps: Vec<Step>) -> Result<Option<Expr>, PostParseError> {
    let mut previous = None;
    for (args, verb, step_span) in steps {
        previous = Some(call(verb.unwrap(), previous, args, step_span)?);
    }
    Ok(previous)
}

/// The arguments, the verb and the source of each step
type Step = (Vec<(Arg, Span)>, Option<String>, Span);

pub(super) fn step_list(node: &TreeNode) -> Result<Vec<Step>, PostParseError> {
    let (mut steps, last) = match branch(node).1 {
        [last] => (Vec::new(), last),
        [before, last] => (step_list(before)?, last),
        _ => unreachable!(),
    };
    steps.push(step(last)?);
    Ok(steps)
}

/// The arguments, the verb and the source of a step; the verb is `None` for 반환해요
/// LinkVerb → VERB-서 | Name VERB-서 (`printf해서`), EndVerb → VERB-요 | Name VERB-요 | 반환해요,
/// AdnominalVerb → VERB-ㄴ | Name VERB-ㄴ (`printf한`)
pub(super) fn step(node: &TreeNode) -> Result<Step, PostParseError> {
    let (args, verb_node) = match branch(node).1 {
        [args, verb_node] => (arguments(args)?, verb_node),
        [verb_node] => (Vec::new(), verb_node),
        _ => unreachable!(),
    };
    let verb_name = match branch(verb_node).1 {
        [TreeNode::Leaf(word)] if word.kind == ParserTokenKind::Keyword(Keyword::Return) => None,
        [word] => Some(verb(word)),
        [function_name, _] => Some(name(function_name)),
        _ => unreachable!(),
    };
    Ok((args, verb_name, span(node)))
}

/// The call of a step: its source starts with the step before, if any (`수를 제곱해서 결과를
/// 더해서` for 더하다) and ends with `step_span`, the source of the step
pub(super) fn call(
    verb: String,
    previous: Option<Expr>,
    args: Vec<(Arg, Span)>,
    step_span: Span,
) -> Result<Expr, PostParseError> {
    let start = previous
        .as_ref()
        .map_or(step_span.start, |previous| previous.span.start);
    let mut all = Vec::new();
    if let Some(previous) = previous {
        all.push(Argument::Previous(previous));
    }
    for arg in args {
        all.push(to_argument(arg)?);
    }
    Ok(Expr {
        kind: ExprKind::Call { verb, args: all },
        span: Span::new(start, step_span.end),
    })
}

/// `X를 반환해요`, or `… 해서 반환해요` that gives the result of the chain. The error is on the argument
/// that is too many or without 을/를, or on the whole chain (`chain_span`) without a value
fn give(
    previous: Option<Expr>,
    args: Vec<(Arg, Span)>,
    chain_span: Span,
) -> Result<StatementKind, PostParseError> {
    let error = |span| PostParseError::new(PostParseErrorKind::GiveArguments, span);
    let mut args = args.into_iter();
    let value = match previous {
        Some(value) => value,
        None => match args.next() {
            Some((Arg::Value(value, Particle::Object), _)) => value,
            Some((_, arg_span)) => return Err(error(arg_span)),
            None => return Err(error(chain_span)),
        },
    };
    if let Some((_, arg_span)) = args.next() {
        return Err(error(arg_span));
    }
    Ok(StatementKind::Return(value))
}

/// Arguments → Argument | Arguments Argument
/// Argument → Operand ArgumentParticle | TypeSpec 로 | TypeSpec Name 를
pub(super) fn arguments(node: &TreeNode) -> Result<Vec<(Arg, Span)>, PostParseError> {
    let (mut args, last) = match branch(node).1 {
        [last] => (Vec::new(), last),
        [before, last] => (arguments(before)?, last),
        _ => unreachable!(),
    };
    let arg = match branch(last).1 {
        [ty, _] if branch(ty).0 == NTerm::TypeSpec => Arg::ToType(type_spec(ty)?),
        [operand, particle] => {
            let [leaf] = branch(particle).1 else {
                unreachable!()
            };
            let ParserTokenKind::Particle(particle) = token(leaf) else {
                unreachable!()
            };
            Arg::Value(expression(operand)?, *particle)
        }
        [ty, variable, _] => Arg::Declared(type_spec(ty)?, name(variable)),
        _ => unreachable!(),
    };
    args.push((arg, span(last)));
    Ok(args)
}
