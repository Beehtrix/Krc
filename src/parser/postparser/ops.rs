use std::fmt;

use super::super::parser_token::{Keyword, ParserTokenKind};
use super::structs::{BinaryOp, Type, UnaryOp};
use crate::lexer::lexer_token::Operator;

// Everything the passes know of an operator, in one place: the token it comes from, how it is
// written, the types it takes and gives, its value on literals. A new operator only has to be
// added here; the codegen keeps its own match, from an operator to its x86 instructions

fn is_number(ty: &Type) -> bool {
    matches!(ty, Type::Int { .. } | Type::Float { .. })
}

impl UnaryOp {
    /// `-`, `~` or `@` before an operand; `Not` has no token: the post-parser builds it for
    /// `아니면` and `아닌 동안`
    pub fn from_token(kind: &ParserTokenKind) -> Self {
        match kind {
            ParserTokenKind::Operator(Operator::Minus) => UnaryOp::Neg,
            ParserTokenKind::Operator(Operator::Tilde) => UnaryOp::BitNot,
            ParserTokenKind::Operator(Operator::At) => UnaryOp::AddrOf,
            kind => panic!("a unary operator was expected, found {kind:?}"),
        }
    }

    /// As the source writes it, for the messages: `아닌` for the negation of a condition
    pub fn source_name(&self) -> String {
        match self {
            UnaryOp::Not => "아닌".to_string(),
            _ => self.to_string(),
        }
    }

    /// The type of `op x` for an `x` of type `ty`; `None` when the operator does not take it
    pub fn result_type(&self, ty: &Type) -> Option<Type> {
        let accepted = match self {
            UnaryOp::Neg => is_number(ty),
            UnaryOp::BitNot => matches!(ty, Type::Int { .. }),
            UnaryOp::Not => *ty == Type::Bool,
            // `@가`: the address of a `가` of any type
            UnaryOp::AddrOf => return Some(Type::Address(Box::new(ty.clone()))),
        };
        accepted.then(|| ty.clone())
    }

    /// `op value` on an integer literal; `None` when it overflows or gives no integer
    pub fn int_value(&self, value: i128) -> Option<i128> {
        match self {
            UnaryOp::Neg => value.checked_neg(),
            UnaryOp::BitNot => Some(!value),
            UnaryOp::Not | UnaryOp::AddrOf => None,
        }
    }

    /// `op value` on a 소수 literal
    pub fn float_value(&self, value: f64) -> Option<f64> {
        match self {
            UnaryOp::Neg => Some(-value),
            UnaryOp::BitNot | UnaryOp::Not | UnaryOp::AddrOf => None,
        }
    }
}

impl fmt::Display for UnaryOp {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let symbol = match self {
            UnaryOp::Neg => "-",
            UnaryOp::BitNot => "~",
            UnaryOp::Not => "!",
            UnaryOp::AddrOf => "@",
        };
        write!(f, "{symbol}")
    }
}

impl BinaryOp {
    /// The operator between two operands: `또는`, `그리고`, or a symbol
    pub fn from_token(kind: &ParserTokenKind) -> Self {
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
                Operator::At => panic!("@ is no binary operator"),
                Operator::AndAnd | Operator::OrOr => {
                    panic!("&& and || are read as 그리고 and 또는 by the pre-parser")
                }
            },
            kind => panic!("a binary operator was expected, found {kind:?}"),
        }
    }

    /// As the source writes it, for the messages: `또는` and `그리고` for the conditions
    pub fn source_name(&self) -> String {
        match self {
            BinaryOp::Or => "또는".to_string(),
            BinaryOp::And => "그리고".to_string(),
            _ => self.to_string(),
        }
    }

    /// The type of `left op right` when both sides have the type `ty`: a 논리 for a comparison
    /// or a condition; `None` when the operator does not take `ty`
    pub fn result_type(&self, ty: &Type) -> Option<Type> {
        match self {
            BinaryOp::Or | BinaryOp::And => (*ty == Type::Bool).then_some(Type::Bool),
            BinaryOp::Eq | BinaryOp::NotEq => Some(Type::Bool),
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                is_number(ty).then_some(Type::Bool)
            }
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div => {
                is_number(ty).then(|| ty.clone())
            }
            BinaryOp::BitOr
            | BinaryOp::BitXor
            | BinaryOp::BitAnd
            | BinaryOp::Shl
            | BinaryOp::Shr
            | BinaryOp::Rem => matches!(ty, Type::Int { .. }).then(|| ty.clone()),
        }
    }

    /// `left op right` on integer literals; `None` when it overflows or gives no integer
    pub fn int_value(&self, left: i128, right: i128) -> Option<i128> {
        match self {
            BinaryOp::Add => left.checked_add(right),
            BinaryOp::Sub => left.checked_sub(right),
            BinaryOp::Mul => left.checked_mul(right),
            BinaryOp::Div => left.checked_div(right),
            BinaryOp::Rem => left.checked_rem(right),
            BinaryOp::BitAnd => Some(left & right),
            BinaryOp::BitOr => Some(left | right),
            BinaryOp::BitXor => Some(left ^ right),
            BinaryOp::Shl => u32::try_from(right).ok().and_then(|r| left.checked_shl(r)),
            BinaryOp::Shr => u32::try_from(right).ok().and_then(|r| left.checked_shr(r)),
            BinaryOp::Or
            | BinaryOp::And
            | BinaryOp::Eq
            | BinaryOp::NotEq
            | BinaryOp::Lt
            | BinaryOp::Le
            | BinaryOp::Gt
            | BinaryOp::Ge => None,
        }
    }

    /// `left op right` on 소수 literals
    pub fn float_value(&self, left: f64, right: f64) -> Option<f64> {
        match self {
            BinaryOp::Add => Some(left + right),
            BinaryOp::Sub => Some(left - right),
            BinaryOp::Mul => Some(left * right),
            BinaryOp::Div => Some(left / right),
            _ => None,
        }
    }
}

impl fmt::Display for BinaryOp {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let symbol = match self {
            BinaryOp::Or => "||",
            BinaryOp::And => "&&",
            BinaryOp::BitOr => "|",
            BinaryOp::BitXor => "^",
            BinaryOp::BitAnd => "&",
            BinaryOp::Eq => "==",
            BinaryOp::NotEq => "!=",
            BinaryOp::Lt => "<",
            BinaryOp::Le => "<=",
            BinaryOp::Gt => ">",
            BinaryOp::Ge => ">=",
            BinaryOp::Shl => "<<",
            BinaryOp::Shr => ">>",
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::Rem => "%",
        };
        write!(f, "{symbol}")
    }
}
