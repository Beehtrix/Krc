use crate::lexer::lexer_token::Punctuation;

use super::super::cfg::parser::TreeNode;
use super::super::cfg::structs::NTerm;
use super::super::parser_token::ParserTokenKind;
use super::post_parse_error::PostParseError;
use super::postparser::{branch, span, token};
use super::structs::{BinaryOp, Expr, ExprKind, UnaryOp};
use super::types::type_spec;

/// Every level from Expression down to Primary, and Operand:
/// - one child: the same value one level lower, the node is crossed
/// - `left OP right`: a `Binary`, `OP right` in UnaryExpression: a `Unary`
/// - Operand → - N: the negative literal
pub(super) fn expression(node: &TreeNode) -> Result<Expr, PostParseError> {
    let (left_side, children) = branch(node);
    let kind = match (left_side, children) {
        (NTerm::Primary, _) => primary(children)?,
        (_, [inner]) => return expression(inner),
        (NTerm::Operand, [_, number]) => match token(number) {
            ParserTokenKind::Int(number) => ExprKind::Int(-number, false, false),
            ParserTokenKind::Float(number) => ExprKind::Float(-number, false),
            kind => panic!("a number was expected, found {kind:?}"),
        },
        (_, [op, operand]) => ExprKind::Unary {
            op: UnaryOp::from_token(token(op)),
            operand: Box::new(expression(operand)?),
        },
        (_, [left, op, right]) => ExprKind::Binary {
            op: BinaryOp::from_token(token(op)),
            left: Box::new(expression(left)?),
            right: Box::new(expression(right)?),
        },
        _ => unreachable!(),
    };
    Ok(Expr {
        kind,
        span: span(node),
    })
}

/// Primary → Int | Float | Str | Bool | Name | 빈 주소 | TypeSpec 의 크기 | ( Expression )
///         | [ Expression ] | Primary [ Expression ]
/// `( Expression )` gives the expression, its span set to the parentheses by `expression`
fn primary(children: &[TreeNode]) -> Result<ExprKind, PostParseError> {
    Ok(match children {
        [leaf] => match token(leaf) {
            ParserTokenKind::Int(number) => ExprKind::Int(*number, false, false),
            ParserTokenKind::Float(number) => ExprKind::Float(*number, false),
            ParserTokenKind::Str(text) => ExprKind::Str(text.clone()),
            ParserTokenKind::Bool(value) => ExprKind::Bool(*value),
            ParserTokenKind::Name(name) => ExprKind::Name(name.clone()),
            kind => panic!("a value was expected, found {kind:?}"),
        },
        [_, _] => ExprKind::Null,
        [TreeNode::Leaf(open), inner, _]
            if open.kind == ParserTokenKind::Punctuation(Punctuation::LBrack) =>
        {
            ExprKind::DeRed(Box::new(expression(inner)?))
        }
        [TreeNode::Leaf(_), inner, _] => expression(inner)?.kind,
        [ty, _, _] => ExprKind::SizeOf(type_spec(ty)?),
        [base, _, index, _] => ExprKind::Index {
            base: Box::new(expression(base)?),
            index: Box::new(expression(index)?),
        },
        _ => unreachable!(),
    })
}

/// `Not` has no token of its own (`아니면`, `아닌 동안`): its span is the one of its operand
pub(super) fn not(expr: Expr) -> Expr {
    let span = expr.span;
    Expr {
        kind: ExprKind::Unary {
            op: UnaryOp::Not,
            operand: Box::new(expr),
        },
        span,
    }
}
