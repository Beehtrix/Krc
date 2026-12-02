use crate::{elf::instructions::Size, lexer::span::Span};

use super::super::parser_token::Particle;

/// The whole file
#[derive(Default)]
pub struct Program {
    pub functions: Vec<Function>,
}

/// `정수를 반환하는 더하다(정수 가, 정수 나) { … }`, or `외부 …(…)` without a body
pub struct Function {
    pub name: String,
    pub mangled_name: String,
    /// The name only: `더하다`, `printf`
    pub span: Span,
    /// `None` without `TYPE을 반환하는`: the function returns nothing
    pub return_type: Option<Type>,
    pub params: Vec<Param>,
    /// `, …` after the last parameter: any number of arguments (`printf`)
    pub variadic: bool,
    /// `None` without a body: declared here, defined elsewhere (the libc, or another file)
    pub body: Option<Vec<Statement>>,
    /// `외부`: a libc function, whose symbol is its name as is
    pub external: bool,
}

/// `정수 가`
pub struct Param {
    pub ty: Type,
    pub name: String,
    /// The name only: `가`
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    /// 정수: 64 bits; `짧은 정수`: 32 bits; `부호 없는 정수`: unsigned
    Int {
        short: bool,
        unsigned: bool,
    },
    /// 소수: 64 bits; `짧은 소수`: 32 bits
    Float {
        short: bool,
    },
    /// 논리
    Bool,
    /// 문자
    Char,
    /// 바이트
    Byte,
    /// `TYPE&` or `TYPE 주소`: a pointer to TYPE
    Address(Box<Type>),
    /// `TYPE N개`: N values of TYPE
    Array(Box<Type>, usize),
    Custom(String),
    /// The type of `빈 주소`: fits any `Address`
    Null,
}

impl Type {
    pub fn is_float(&self) -> bool {
        matches!(self, Type::Float { .. })
    }

    pub fn is_unsigned(&self) -> bool {
        match self {
            Type::Int { unsigned, .. } => *unsigned,
            Type::Float { .. } => false,
            _ => true,
        }
    }

    pub fn size(&self) -> usize {
        match self {
            Type::Int { short: true, .. } => 4,
            Type::Int { short: false, .. } => 8,
            Type::Float { short: true } => 4,
            Type::Float { short: false } => 8,
            Type::Address(_) => 8,
            Type::Array(ty, nb) => ty.size() * (*nb),
            Type::Char => 1,
            Type::Byte => 1,
            Type::Bool => 1,
            _ => unimplemented!(),
        }
    }

    pub fn to_elf_size(&self) -> Option<Size> {
        match self {
            Type::Int { short: true, .. } => Some(Size::U32),
            Type::Int { short: false, .. } => Some(Size::U64),
            Type::Float { short: true } => Some(Size::U32),
            Type::Float { short: false } => Some(Size::U64),
            Type::Address(_) => Some(Size::U64),
            Type::Array(_, _) => Some(Size::U64),
            Type::Char => Some(Size::U8),
            Type::Byte => Some(Size::U8),
            Type::Bool => Some(Size::U8),
            _ => None,
        }
    }

    /// As the source writes it, for the messages
    pub fn source_name(&self) -> String {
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

/// A statement and its source, from its first token to its `.`
pub struct Statement {
    pub kind: StatementKind,
    pub span: Span,
}

pub enum StatementKind {
    Declare(Declare),
    Init(Init),
    /// A chain ending with `반환해요`: `(가 + 나)를 반환해요.`
    Return(Expr),
    /// A chain ending with any other verb, its result unused: `"%ld\n"과 결과를 printf해요.`
    Call(Expr),
    If(If),
    While(While),
    For(For),
    /// 그만해요
    Break,
    /// 넘어가요
    Continue,

    ///
    Store {
        place: Expr,
        value: Expr,
    },
}

/// `수는 정수예요.`: a variable without a value yet
pub struct Declare {
    pub name: String,
    pub ty: Type,
}

/// `결과는 0이에요.`, `고정된 끝은 10이에요.`, `합은 3과 4를 더한 값이에요.`; the converter makes it a
/// reassignment when `name` is already declared
pub struct Init {
    pub name: String,
    pub value: Expr,
    /// `고정된`
    pub constant: bool,
}

/// `만약 COND면 { … } 아니면 { … }`; `아니면 만약` is an `If` alone in `otherwise`
pub struct If {
    pub condition: Expr,
    pub then: Vec<Statement>,
    pub otherwise: Option<Vec<Statement>>,
}

/// `COND인 동안 { … }`; `COND이 아닌 동안` has its condition negated
pub struct While {
    pub condition: Expr,
    pub body: Vec<Statement>,
}

/// `수를 1부터 끝까지 세면서 { … }`: from `from` included to `until` excluded
pub struct For {
    pub variable: String,
    /// `정수 수를 …`: the variable is declared by the loop
    pub ty: Option<Type>,
    pub from: Expr,
    pub until: Expr,
    pub body: Vec<Statement>,
}

/// An expression and its source: `(가 + 나)` with its parentheses, a call from the first argument
/// of its chain to its verb
#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum ExprKind {
    Int(i64, bool, bool),
    Float(f64, bool),
    Str(String),
    Bool(bool),
    Name(String),
    /// `빈 주소`
    Null,
    /// `정수의 크기`
    SizeOf(Type),
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// One step of a chain: `수를 제곱해서` → `제곱하다(수)`. The step before it gives its first
    /// argument: `수를 제곱해서 결과를 더해서` → `더하다(제곱하다(수), 결과)`
    Call {
        verb: String,
        args: Vec<Argument>,
    },

    /// `[위치]`: the value at the address 위치
    DeRed(Box<Expr>),
    /// `가[2]`: the element 2 of the array 가
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
}

/// An argument of a call, with its particle: the particle says its role (`결과에`: into 결과)
#[derive(Debug)]
pub enum Argument {
    /// `가를`, `3과`, `결과에`, `1부터`, `끝까지`
    Value { value: Expr, particle: Particle },
    /// The result of the step before, always the first argument: in `수를 제곱해서 결과를 더해서`,
    /// `제곱하다(수)` for 더하다
    Previous(Expr),
    /// `정수로`: a target type (`바꾸다`)
    ToType(Type),
}

#[derive(Debug, Clone, Copy)]
pub enum UnaryOp {
    /// `-`
    Neg,
    /// `~`
    BitNot,
    /// No token: `아니면`, `아닌 동안`
    Not,

    /// addresses &
    AddrOf,
}

#[derive(Debug, Clone, Copy)]
pub enum BinaryOp {
    /// 또는
    Or,
    /// 그리고
    And,
    BitOr,
    BitXor,
    BitAnd,
    Eq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Shl,
    Shr,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}
