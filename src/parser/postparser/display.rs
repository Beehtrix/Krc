use std::fmt;

use super::structs::{
    Argument, Declare, Expr, ExprKind, For, Function, If, Init, Param, Program, Statement,
    StatementKind, Type, While,
};

/// The AST as pseudo-code: one function after the other, blocks indented by 4 spaces
impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (i, function) in self.functions.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{function}")?;
        }
        Ok(())
    }
}

/// `fn 더하다(int 가, int 나) -> int { … }`, `extern fn printf(char& 형식, ...) -> int`
impl fmt::Display for Function {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.external {
            write!(f, "extern ")?;
        }
        let mut params: Vec<String> = self.params.iter().map(Param::to_string).collect();
        if self.variadic {
            params.push("...".to_string());
        }
        write!(f, "fn {}({})", self.name, params.join(", "))?;
        if let Some(return_type) = &self.return_type {
            write!(f, " -> {return_type}")?;
        }
        match &self.body {
            Some(body) => {
                writeln!(f, " {{")?;
                block(f, body, 1)?;
                writeln!(f, "}}")
            }
            None => writeln!(f),
        }
    }
}

impl fmt::Display for Param {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {}", self.ty, self.name)
    }
}

/// `int`, `short unsigned int`, `float&`, `int[10]`
impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Type::Int { short, unsigned } => {
                if *short {
                    write!(f, "short ")?;
                }
                if *unsigned {
                    write!(f, "unsigned ")?;
                }
                write!(f, "int")
            }
            Type::Float { short: true } => write!(f, "short float"),
            Type::Float { short: false } => write!(f, "float"),
            Type::Bool => write!(f, "bool"),
            Type::Char => write!(f, "char"),
            Type::Byte => write!(f, "byte"),
            // `@` before the type, as in the language; `[]` binds first, so `@int[3]` is an array
            // of addresses and an address of an array needs the parentheses
            Type::Address(ty) if matches!(**ty, Type::Array(..)) => write!(f, "@({ty})"),
            Type::Address(ty) => write!(f, "@{ty}"),
            Type::Array(ty, count) => write!(f, "{ty}[{count}]"),
            Type::Custom(name) => write!(f, "{name}"),
            Type::Null => write!(f, "null"),
        }
    }
}

/// Each statement on its own line at `depth`, the blocks inside one level deeper
fn block(f: &mut fmt::Formatter, statements: &[Statement], depth: usize) -> fmt::Result {
    for statement in statements {
        write!(f, "{}", "    ".repeat(depth))?;
        line(f, statement, depth)?;
    }
    Ok(())
}

/// One statement, already indented; ends with its newline
fn line(f: &mut fmt::Formatter, statement: &Statement, depth: usize) -> fmt::Result {
    let indent = "    ".repeat(depth);
    match &statement.kind {
        StatementKind::Declare(Declare { name, ty }) => writeln!(f, "let {name}: {ty}"),
        StatementKind::Init(Init {
            name,
            value,
            constant,
        }) => writeln!(
            f,
            "{} {name} = {value}",
            if *constant { "const" } else { "let" }
        ),
        StatementKind::Return(value) => writeln!(f, "return {value}"),
        StatementKind::Call(call) => writeln!(f, "{call}"),
        StatementKind::If(If {
            condition,
            then,
            otherwise,
        }) => {
            writeln!(f, "if {condition} {{")?;
            block(f, then, depth + 1)?;
            match otherwise.as_deref() {
                None => writeln!(f, "{indent}}}"),
                // `아니면 만약`: `} else if …` instead of a nested block
                Some([inner]) if matches!(inner.kind, StatementKind::If(_)) => {
                    write!(f, "{indent}}} else ")?;
                    line(f, inner, depth)
                }
                Some(otherwise) => {
                    writeln!(f, "{indent}}} else {{")?;
                    block(f, otherwise, depth + 1)?;
                    writeln!(f, "{indent}}}")
                }
            }
        }
        StatementKind::While(While { condition, body }) => {
            writeln!(f, "while {condition} {{")?;
            block(f, body, depth + 1)?;
            writeln!(f, "{indent}}}")
        }
        StatementKind::For(For {
            variable,
            ty,
            from,
            until,
            body,
        }) => {
            match ty {
                Some(ty) => write!(f, "for {variable}: {ty}")?,
                None => write!(f, "for {variable}")?,
            }
            writeln!(f, " in {from}..{until} {{")?;
            block(f, body, depth + 1)?;
            writeln!(f, "{indent}}}")
        }
        StatementKind::Break => writeln!(f, "break"),
        StatementKind::Continue => writeln!(f, "continue"),
        StatementKind::Store { place, value } => writeln!(f, "{place} = {value}"),
    }
}

/// An operand of an operator: in parentheses when it is itself an operation, `(a + b) * c`
fn operand(expr: &Expr) -> String {
    match expr.kind {
        ExprKind::Binary { .. } => format!("({expr})"),
        _ => expr.to_string(),
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.kind {
            ExprKind::Int(number, _, _) => write!(f, "{number}"),
            ExprKind::Float(number, _) => write!(f, "{number:?}"),
            ExprKind::Str(text) => write!(f, "{text:?}"),
            ExprKind::Bool(value) => write!(f, "{value}"),
            ExprKind::Name(name) => write!(f, "{name}"),
            ExprKind::Null => write!(f, "null"),
            ExprKind::SizeOf(ty) => write!(f, "sizeof({ty})"),
            ExprKind::Unary { op, operand: inner } => write!(f, "{op}{}", operand(inner)),
            ExprKind::Binary { op, left, right } => {
                write!(f, "{} {op} {}", operand(left), operand(right))
            }
            ExprKind::Call { verb, args } => {
                let args: Vec<String> = args.iter().map(Argument::to_string).collect();
                write!(f, "{verb}({})", args.join(", "))
            }
            // the Krc notation: `[위치]`, the value at the address
            ExprKind::DeRed(address) => write!(f, "[{address}]"),
            ExprKind::Index { base, index } => write!(f, "{base}[{index}]"),
        }
    }
}

/// Only the value: the particle has already given the argument its role
impl fmt::Display for Argument {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Argument::Value { value, .. } => write!(f, "{value}"),
            Argument::Previous(value) => write!(f, "{value}"),
            Argument::ToType(ty) => write!(f, "{ty}"),
        }
    }
}
