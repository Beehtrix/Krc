use crate::parser::postparser::structs::{Expr, ExprKind, Type};

use super::convert_error::{ConvertError, ConvertErrorKind};

// What the converter checks on a type, and the value of a literal it needs for that
impl Type {
    /// Whether `expr`, of this type, goes where `expected` goes: the same type, or a literal that
    /// takes the expected type when its value fits in it (`0` for a 짧은 정수, `1.5` for a 짧은 소수,
    /// `빈 주소` for any 주소); an address to nothing (`없음은 빈 주소예요.`) takes any address and
    /// goes into any, as void* in C
    pub(super) fn fits(&self, expr: &Expr, expected: &Type) -> bool {
        if self == expected {
            return true;
        }
        match (self, expected) {
            (Type::Int { .. }, Type::Int { .. }) => expr
                .int_value()
                .is_some_and(|value| expected.int_fits(value)),
            (Type::Float { .. }, Type::Float { .. }) => expr
                .float_value()
                .is_some_and(|value| expected.float_fits(value)),
            (Type::Null, Type::Address(_)) => matches!(expr.kind, ExprKind::Null),
            (Type::Address(from), Type::Address(to)) => **from == Type::Null || **to == Type::Null,
            _ => false,
        }
    }

    /// The error of a literal that does not fit in `expected` because of its value, not its type:
    /// `-1` for a 부호 없는 정수, `5000000000` for a 짧은 정수
    pub(super) fn range_error(&self, expr: &Expr, expected: &Type) -> Option<ConvertError> {
        let literal = match (self, expected) {
            (Type::Int { .. }, Type::Int { .. }) => expr.int_value().is_some(),
            (Type::Float { .. }, Type::Float { .. }) => expr.float_value().is_some(),
            _ => false,
        };
        if !literal || self.fits(expr, expected) {
            return None;
        }
        let kind = ConvertErrorKind::LiteralOutOfRange(expected.source_name());
        Some(ConvertError::new(kind, expr.span))
    }

    /// Whether `value` fits in this 정수: of 32 bits when `short`, of 64 bits otherwise, never
    /// negative when `unsigned`; never in another type
    fn int_fits(&self, value: i128) -> bool {
        let Type::Int { short, unsigned } = self else {
            return false;
        };
        let (min, max) = match (short, unsigned) {
            (true, false) => (i32::MIN as i128, i32::MAX as i128),
            (true, true) => (0, u32::MAX as i128),
            (false, false) => (i64::MIN as i128, i64::MAX as i128),
            (false, true) => (0, u64::MAX as i128),
        };
        (min..=max).contains(&value)
    }

    /// Whether `value` fits in this 소수: of 32 bits when `short`, of 64 bits otherwise; never in
    /// another type
    fn float_fits(&self, value: f64) -> bool {
        let Type::Float { short } = self else {
            return false;
        };
        value.is_finite() && (!short || value.abs() <= f32::MAX as f64)
    }

    /// Whether `바꾸다` converts this type (`from`) to `to`: between the numbers, 논리, 문자 and 바이트, between
    /// the 주소, and between a 주소 and a 정수 of 64 bits, like the casts of C
    pub(super) fn can_cast(&self, to: &Type) -> bool {
        let from = self;
        let scalar = |ty: &Type| {
            matches!(
                ty,
                Type::Int { .. } | Type::Float { .. } | Type::Bool | Type::Char | Type::Byte
            )
        };
        let address = |ty: &Type| matches!(ty, Type::Address(_) | Type::Null);
        let long = |ty: &Type| matches!(ty, Type::Int { short: false, .. });
        from == to
            || (scalar(from) && scalar(to))
            || (address(from) && (matches!(to, Type::Address(_)) || long(to)))
            || (long(from) && matches!(to, Type::Address(_)))
    }

    /// As the source writes it, for the messages
    pub(super) fn source_name(&self) -> String {
        match self {
            Type::Int { short, unsigned } => {
                let short = if *short { "짧은 " } else { "" };
                let unsigned = if *unsigned { "부호 없는 " } else { "" };
                format!("{short}{unsigned}정수")
            }
            Type::Float { short: true } => "짧은 소수".to_string(),
            Type::Float { short: false } => "소수".to_string(),
            Type::Bool => "논리".to_string(),
            Type::Char => "문자".to_string(),
            Type::Byte => "바이트".to_string(),
            Type::Address(ty) => format!("{} 주소", ty.source_name()),
            Type::Array(ty, count) => format!("{} {count}개", ty.source_name()),
            Type::Custom(name) => name.clone(),
            Type::Null => "nothing".to_string(),
        }
    }
}

impl Expr {
    /// The value of an integer literal, maybe with `-` or computed from other literals: `-(1 + 2)`
    /// is -3; `None` for an expression that is no literal, or whose computation overflows
    fn int_value(&self) -> Option<i128> {
        match &self.kind {
            ExprKind::Int(value, _, _) => Some(*value as i128),
            ExprKind::Unary { op, operand } => op.int_value(operand.int_value()?),
            ExprKind::Binary { op, left, right } => {
                let (left, right) = (left.int_value()?, right.int_value()?);
                op.int_value(left, right)
            }
            _ => None,
        }
    }

    /// The value of a 소수 literal, maybe with `-` or computed from other literals
    fn float_value(&self) -> Option<f64> {
        match &self.kind {
            ExprKind::Float(value, _) => Some(*value),
            ExprKind::Unary { op, operand } => op.float_value(operand.float_value()?),
            ExprKind::Binary { op, left, right } => {
                let (left, right) = (left.float_value()?, right.float_value()?);
                op.float_value(left, right)
            }
            _ => None,
        }
    }
}
