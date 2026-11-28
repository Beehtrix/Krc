use super::super::cfg::parser::TreeNode;
use super::super::cfg::structs::NTerm;
use super::super::parser_token::{Keyword, ParserTokenKind};
use super::post_parse_error::PostParseError;
use super::postparser::{branch, span, token};
use super::structs::{BinaryOp, Expr, ExprKind, UnaryOp};
use super::types::type_spec;
use crate::lexer::lexer_token::Operator;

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
            op: unary_op(token(op)),
            operand: Box::new(expression(operand)?),
        },
        (_, [left, op, right]) => ExprKind::Binary {
            op: binary_op(token(op)),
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
        [TreeNode::Leaf(_), inner, _] => expression(inner)?.kind,
        [ty, _, _] => ExprKind::SizeOf(type_spec(ty)?),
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

fn unary_op(kind: &ParserTokenKind) -> UnaryOp {
    match kind {
        ParserTokenKind::Operator(Operator::Minus) => UnaryOp::Neg,
        ParserTokenKind::Operator(Operator::Tilde) => UnaryOp::BitNot,
        kind => panic!("a unary operator was expected, found {kind:?}"),
    }
}

fn binary_op(kind: &ParserTokenKind) -> BinaryOp {
    match kind {
        ParserTokenKind::Keyword(Keyword::Or) => BinaryOp::Or,
        ParserTokenKind::Keyword(Keyword::And) => BinaryOp::And,
        ParserTokenKind::Operator(op) => match op {
            Operator::Pipe => BinaryOp::BitOr,
            Operator::Caret => BinaryOp::BitXor,
            Operator::Amp => BinaryOp::BitAnd,
            Operator::EqEq => BinaryOp::Eq,
            Operator::NotEq => BinaryOp::NotEq,
            Operator::Lt => BinaryOp::Lt,
            Operator::Le => BinaryOp::Le,
            Operator::Gt => BinaryOp::Gt,
            Operator::Ge => BinaryOp::Ge,
            Operator::Shl => BinaryOp::Shl,
            Operator::Shr => BinaryOp::Shr,
            Operator::Plus => BinaryOp::Add,
            Operator::Minus => BinaryOp::Sub,
            Operator::Star => BinaryOp::Mul,
            Operator::Slash => BinaryOp::Div,
            Operator::Percent => BinaryOp::Rem,
            Operator::Tilde => panic!("~ is no binary operator"),
        },
        kind => panic!("a binary operator was expected, found {kind:?}"),
    }
}
