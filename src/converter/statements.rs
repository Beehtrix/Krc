use super::expressions::Callee;
use super::ir::structs::{Function as IrFunc, Instr as IrInstr, Operand as IrOperand};
use super::scope::LoopLabels;
use crate::lexer::span::Span;
use crate::parser::postparser::structs::{
    Argument, BinaryOp, Declare, Expr, ExprKind, For, Function, If, Init, Statement, StatementKind,
    Type, UnaryOp, While,
};

use super::convert_error::{ConvertError, ConvertErrorKind};
use super::converter::Converter;
use super::expressions::operand;
use super::scope::{BlockKind, Scope, Variable};

impl<'a> Converter<'a> {
    /// TODO !!!
    /// The operand of `condition`, which must be a 논리; the instructions that compute it are
    /// pushed into `instrs`
    fn convert_cond(
        &mut self,
        condition: &Expr,
        scope: &Scope,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> Result<IrOperand, ConvertError> {
        match self.get_type(condition, scope)? {
            Type::Bool => self.convert_expr(condition, scope, ir_func, instrs),
            _ => Err(ConvertError::new(ConvertErrorKind::NotBool, condition.span)),
        }
    }

    /// `[위치]` or `가[2]` read into a new variable, of the type of the value there
    fn convert_load(
        &mut self,
        place: &Expr,
        scope: &Scope,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> Result<IrOperand, ConvertError> {
        let (addr, ty) = self.place_address(place, scope, ir_func, instrs)?;
        let dest = ir_func.new_var(ty);
        instrs.push(IrInstr::Load {
            dest: dest.clone(),
            addr,
        });
        Ok(IrOperand::Var(dest))
    }

    /// The address of `place` and the type of the value there; `get_type` checks the brackets:
    /// - `가`, the base of `가[2]`: `@가`
    /// - `[위치]`: the value of 위치
    /// - `가[2]`: the address of 가 (the value of 가 if it is an address), plus 2 times the size of
    ///   an element
    fn place_address(
        &mut self,
        place: &Expr,
        scope: &Scope,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> Result<(IrOperand, Type), ConvertError> {
        let ty = self.get_type(place, scope)?;
        let addr = match &place.kind {
            ExprKind::DeRed(address) => {
                return Ok((self.convert_expr(address, scope, ir_func, instrs)?, ty));
            }
            ExprKind::Name(_) => {
                let var = self.convert_expr(place, scope, ir_func, instrs)?;
                let addr = ir_func.new_var(Type::Address(Box::new(ty.clone())));
                instrs.push(IrInstr::AddrOf {
                    addr: var,
                    dest: addr.clone(),
                });
                addr
            }
            ExprKind::Index { base, index } => {
                // an address already is where its elements start; an array is not a value
                let base = match self.get_type(base, scope)? {
                    Type::Address(_) => self.convert_expr(base, scope, ir_func, instrs)?,
                    _ => self.place_address(base, scope, ir_func, instrs)?.0,
                };
                let index = self.long_index(index, scope, ir_func, instrs)?;
                let long = Type::Int {
                    short: false,
                    unsigned: false,
                };
                let offset = ir_func.new_var(long);
                instrs.push(IrInstr::Binary {
                    dest: offset.clone(),
                    op: BinaryOp::Mul,
                    left: index,
                    right: IrOperand::Int(ty.size() as i64, false, false),
                });
                let addr = ir_func.new_var(Type::Address(Box::new(ty.clone())));
                instrs.push(IrInstr::Binary {
                    dest: addr.clone(),
                    op: BinaryOp::Add,
                    left: base,
                    right: IrOperand::Var(offset),
                });
                addr
            }
            _ => unreachable!("get_type gives an array type only to a variable: {place}"),
        };
        Ok((IrOperand::Var(addr), ty))
    }

    /// `index` on 8 bytes, as the address it is added to: a 짧은 정수 goes through a Cast
    fn long_index(
        &mut self,
        index: &Expr,
        scope: &Scope,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> Result<IrOperand, ConvertError> {
        let index_ty = self.get_type(index, scope)?;
        let op = self.convert_expr(index, scope, ir_func, instrs)?;
        if index_ty.size() == 8 {
            return Ok(op);
        }
        let long = ir_func.new_var(Type::Int {
            short: false,
            unsigned: false,
        });
        instrs.push(IrInstr::Cast {
            dest: long.clone(),
            src: op,
        });
        Ok(IrOperand::Var(long))
    }

    /// The operand of `expr`; the instructions that compute it are pushed into `instrs`
    fn convert_expr(
        &mut self,
        expr: &Expr,
        scope: &Scope,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>, // pushed into: no Vec to concatenate
    ) -> Result<IrOperand, ConvertError> {
        if let Some(leaf) = operand(expr, scope, &mut self.ir) {
            return Ok(leaf);
        }
        let ty = self.get_type(expr, scope)?; // checks + type of the result
        match &expr.kind {
            ExprKind::Binary { .. } => self.convert_binary(expr, ty, scope, ir_func, instrs),
            ExprKind::Unary { op, operand } => {
                self.convert_unary(*op, operand, ty, scope, ir_func, instrs)
            }
            ExprKind::Call { verb, args } => {
                self.convert_call_value(verb, args, expr.span, ty, scope, ir_func, instrs)
            }
            ExprKind::Str(str) => Ok(IrOperand::DataAddress(self.ir.string_id(str))),
            ExprKind::SizeOf(ty) => Ok(IrOperand::Int(ty.size() as i64, false, false)),
            ExprKind::DeRed(_) | ExprKind::Index { .. } => {
                self.convert_load(expr, scope, ir_func, instrs)
            }
            _ => unimplemented!(),
        }
    }

    /// `op` as a value of type `expected`, once `fits` accepted it: a literal takes the size of
    /// `expected` (2.5 on 4 bytes for a 짧은 소수), a 소수 of the other size goes through a Cast
    fn fit_operand(
        &mut self,
        op: IrOperand,
        expected: &Type,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> IrOperand {
        match (op, expected) {
            (IrOperand::Float(id), Type::Float { short }) => {
                let value = self.ir.floats[id].0;
                IrOperand::Float(self.ir.float_id(value, *short))
            }
            (IrOperand::Int(value, _, _), Type::Int { short, unsigned }) => {
                IrOperand::Int(value, *short, *unsigned)
            }
            // a 소수 computed from literals, (1.5 + 2.0) for a 짧은 소수
            (IrOperand::Var(var), Type::Float { .. })
                if var.ty.is_float() && var.ty != *expected =>
            {
                let dest = ir_func.new_var(expected.clone());
                instrs.push(IrInstr::Cast {
                    dest: dest.clone(),
                    src: IrOperand::Var(var),
                });
                IrOperand::Var(dest)
            }
            (op, _) => op,
        }
    }

    /// The arguments of a call to `func`, each fitted to its parameter; after the parameters of a
    /// variadic, a 짧은 소수 goes as a 소수, as C promotes it
    fn fit_args(
        &mut self,
        operands: Vec<IrOperand>,
        func: &Function,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> Vec<IrOperand> {
        let double = Type::Float { short: false };
        let mut args = Vec::new();
        for (i, op) in operands.into_iter().enumerate() {
            let expected = func.params.get(i).map_or(&double, |param| &param.ty);
            args.push(self.fit_operand(op, expected, ir_func, instrs));
        }
        args
    }

    /// `left op right` (`expr`, an ExprKind::Binary) into a new variable of type `ty`
    fn convert_binary(
        &mut self,
        expr: &Expr,
        ty: Type,
        scope: &Scope,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> Result<IrOperand, ConvertError> {
        let ExprKind::Binary { op, left, right } = &expr.kind else {
            unreachable!("convert_binary is only called on an ExprKind::Binary")
        };
        let op = *op;
        let operand_ty = self.common_type(left, right, scope)?.unwrap_or(ty.clone());

        // 그리고 / 또는 in short-circuit: right is computed only when left does not decide.
        // 그리고: `t = left ; JumpIfNot t, end ; t = right ; end:`
        // 또는: `t = left ; JumpIfNot t, rhs ; Jump end ; rhs: t = right ; end:`
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            let dest = ir_func.new_var(ty);
            let n = ir_func.labels.len();
            let (rhs, end) = (format!("logic_{n}_rhs"), format!("logic_{n}_end"));
            // registered now, so that a 그리고 inside left or right takes the next numbers
            ir_func.label_id(&rhs);
            ir_func.label_id(&end);

            let left = self.convert_expr(left, scope, ir_func, instrs)?;
            instrs.push(IrInstr::Copy {
                dest: dest.clone(),
                src: left,
            });
            let cond = IrOperand::Var(dest.clone());
            if matches!(op, BinaryOp::And) {
                let target = ir_func.label_id(&end);
                instrs.push(IrInstr::JumpIfNot { cond, target });
            } else {
                let target = ir_func.label_id(&rhs);
                instrs.push(IrInstr::JumpIfNot { cond, target });
                instrs.push(IrInstr::Jump(ir_func.label_id(&end)));
                instrs.push(IrInstr::Label(ir_func.label_id(&rhs)));
            }
            let right = self.convert_expr(right, scope, ir_func, instrs)?;
            instrs.push(IrInstr::Copy {
                dest: dest.clone(),
                src: right,
            });
            instrs.push(IrInstr::Label(ir_func.label_id(&end)));
            return Ok(IrOperand::Var(dest));
        }

        let left = self.convert_expr(left, scope, ir_func, instrs)?;
        let right = self.convert_expr(right, scope, ir_func, instrs)?;
        // a literal beside a 짧은 value takes its size; a comparison fits its sides to each other
        let left = self.fit_operand(left, &operand_ty, ir_func, instrs);
        let right = self.fit_operand(right, &operand_ty, ir_func, instrs);
        let dest = ir_func.new_var(ty);
        instrs.push(IrInstr::Binary {
            dest: dest.clone(),
            op,
            left,
            right,
        });
        Ok(IrOperand::Var(dest.clone()))
    }

    /// `op operand` into a new variable of type `ty`
    fn convert_unary(
        &mut self,
        op: UnaryOp,
        operand: &Expr,
        ty: Type,
        scope: &Scope,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> Result<IrOperand, ConvertError> {
        if matches!(op, UnaryOp::AddrOf) && matches!(operand.kind, ExprKind::Index { .. }) {
            let (addr, _) = self.place_address(operand, scope, ir_func, instrs)?;
            return Ok(addr);
        }

        let src = self.convert_expr(operand, scope, ir_func, instrs)?;
        let dest = ir_func.new_var(ty);
        instrs.push(match op {
            UnaryOp::AddrOf => IrInstr::AddrOf {
                addr: src,
                dest: dest.clone(),
            },
            _ => IrInstr::Unary {
                dest: dest.clone(),
                op,
                src,
            },
        });
        Ok(IrOperand::Var(dest))
    }

    /// A call whose result is used: a Call, or a Cast for 바꾸다, into a new variable of type `ty`
    #[allow(clippy::too_many_arguments)]
    fn convert_call_value(
        &mut self,
        verb: &str,
        args: &[Argument],
        span: Span,
        ty: Type,
        scope: &Scope,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> Result<IrOperand, ConvertError> {
        let callee = self.resolve_call(verb, args, scope, span)?;
        let mut operands = self.convert_args(args, scope, ir_func, instrs)?;
        let dest = ir_func.new_var(ty);
        match callee {
            Callee::Function(func) => {
                let args = self.fit_args(operands, func, ir_func, instrs);
                instrs.push(IrInstr::Call {
                    dest: Some(dest.clone()),
                    symbol: func.mangled_name.clone(),
                    args,
                })
            }
            // 바꾸다: a single value, the cast reads both types in vars
            Callee::Cast(_) => instrs.push(IrInstr::Cast {
                dest: dest.clone(),
                src: operands.remove(0),
            }),
        }
        Ok(IrOperand::Var(dest))
    }

    /// The operands of the values given to a call; `정수로` (the target type) gives none
    fn convert_args(
        &mut self,
        args: &[Argument],
        scope: &Scope,
        ir_func: &mut IrFunc,
        instrs: &mut Vec<IrInstr>,
    ) -> Result<Vec<IrOperand>, ConvertError> {
        let mut operands = Vec::new();
        for arg in args {
            match arg {
                Argument::Value { value, .. } | Argument::Previous(value) => {
                    operands.push(self.convert_expr(value, scope, ir_func, instrs)?);
                }
                Argument::ToType(_) => {}
            }
        }
        Ok(operands)
    }

    /// `수를 1부터 끝까지 세면서 { … }`: the variable and the bounds are the same 정수 type, `끝`
    /// excluded. `var = from ; Jump check ; start: var = var + 1 ; check: JumpIfNot var < until,
    /// end ; body ; Jump start ; end:`: the increment is at start, so 넘어가요 runs it
    fn convert_for_loop(
        &mut self,
        parent: &Scope,
        for_loop: &'a For,
        span: Span,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        let (label_start, label_end) = parent.generate_labels("loop", "start");
        let mut scope = Scope::new(
            BlockKind::Loop(LoopLabels {
                label_start: label_start.clone(),
                label_end: label_end.clone(),
            }),
            Some(parent),
        );
        let (ty, var) = match &for_loop.ty {
            // `정수 수를 …`: declared by the loop, in its own scope
            Some(ty) => {
                let var = ir_func.new_var(ty.clone());
                let variable = Variable {
                    ty: ty.clone(),
                    constant: false,
                    var_id: var.clone(),
                };
                scope.declare(&for_loop.variable, variable, span)?;
                (ty.clone(), var)
            }
            // `수를 …`: a variable of the blocks around, that the loop changes
            None => {
                let Some(var) = parent.find_variable(&for_loop.variable) else {
                    let kind = ConvertErrorKind::UnknownVariable(for_loop.variable.clone());
                    return Err(ConvertError::new(kind, span));
                };
                if var.constant {
                    let kind = ConvertErrorKind::AssignToConstant(for_loop.variable.clone());
                    return Err(ConvertError::new(kind, span));
                }
                (var.ty.clone(), var.var_id.clone())
            }
        };
        let Type::Int { short, unsigned } = ty else {
            return Err(ConvertError::new(ConvertErrorKind::NotInteger, span));
        };
        for bound in [&for_loop.from, &for_loop.until] {
            let bound_ty = self.get_type(bound, parent)?;
            if !bound_ty.fits(bound, &ty) {
                if let Some(err) = bound_ty.range_error(bound, &ty) {
                    return Err(err);
                }
                return Err(ConvertError::new(ConvertErrorKind::NotInteger, bound.span));
            }
        }
        let label_check = format!("{label_start}_check");
        let mut instrs = vec![];
        let from = self.convert_expr(&for_loop.from, parent, ir_func, &mut instrs)?;
        let from = self.fit_operand(from, &ty, ir_func, &mut instrs);
        instrs.push(IrInstr::Copy {
            dest: var.clone(),
            src: from,
        });
        instrs.push(IrInstr::Jump(ir_func.label_id(&label_check)));
        instrs.push(IrInstr::Label(ir_func.label_id(&label_start)));
        instrs.push(IrInstr::Binary {
            dest: var.clone(),
            op: BinaryOp::Add,
            left: IrOperand::Var(var.clone()),
            right: IrOperand::Int(1, short, unsigned),
        });
        // until is computed again at each turn, as the condition of a C for
        instrs.push(IrInstr::Label(ir_func.label_id(&label_check)));
        let until = self.convert_expr(&for_loop.until, parent, ir_func, &mut instrs)?;
        let until = self.fit_operand(until, &ty, ir_func, &mut instrs);
        let cond = ir_func.new_var(Type::Bool);
        instrs.push(IrInstr::Binary {
            dest: cond.clone(),
            op: BinaryOp::Lt,
            left: IrOperand::Var(var),
            right: until,
        });
        instrs.push(IrInstr::JumpIfNot {
            cond: IrOperand::Var(cond),
            target: ir_func.label_id(&label_end),
        });
        instrs.append(&mut self.convert_block(&for_loop.body, &scope, ir_func)?);
        instrs.push(IrInstr::Jump(ir_func.label_id(&label_start)));
        instrs.push(IrInstr::Label(ir_func.label_id(&label_end)));
        Ok(instrs)
    }

    /// TODO !!!
    fn convert_while_loop(
        &mut self,
        parent: &Scope,
        while_loop: &'a While,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        let (label_start, label_end) = parent.generate_labels("loop", "start");
        let scope = Scope::new(
            BlockKind::Loop(LoopLabels {
                label_start: label_start.clone(),
                label_end: label_end.clone(),
            }),
            Some(parent),
        );
        let mut cond_instrs: Vec<IrInstr> = vec![IrInstr::Label(ir_func.label_id(&label_start))];

        let cond = self.convert_cond(&while_loop.condition, parent, ir_func, &mut cond_instrs)?;

        cond_instrs.push(IrInstr::JumpIfNot {
            cond,
            target: ir_func.label_id(&label_end),
        });

        let mut block_instrs = self.convert_block(&while_loop.body, &scope, ir_func)?;
        cond_instrs.append(&mut block_instrs);
        cond_instrs.push(IrInstr::Jump(ir_func.label_id(&label_start)));
        cond_instrs.push(IrInstr::Label(ir_func.label_id(&label_end)));
        Ok(cond_instrs)
    }

    /// `수는 정수예요.`: adds the variable to `scope`
    fn convert_declare(
        &mut self,
        scope: &mut Scope,
        declare: &'a Declare,
        span: Span,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        let var = ir_func.new_var(declare.ty.clone());

        scope.declare(
            &declare.name,
            Variable {
                ty: declare.ty.clone(),
                constant: false,
                var_id: var.clone(),
            },
            span,
        )?;

        let mut instr: Vec<IrInstr> = vec![];
        match declare.ty {
            Type::Int { short, unsigned } => instr.push(IrInstr::Copy {
                dest: var,
                src: IrOperand::Int(0, short, unsigned),
            }),
            Type::Float { short } => {
                instr.push(IrInstr::Copy {
                    dest: var,
                    src: IrOperand::Float(self.ir.float_id(0., short)),
                });
            }
            Type::Bool | Type::Char | Type::Byte => {
                instr.push(IrInstr::Copy {
                    dest: var,
                    src: IrOperand::Bool(false),
                });
            }

            Type::Address(_) | Type::Null => {
                instr.push(IrInstr::Copy {
                    dest: var,
                    src: IrOperand::Null,
                });
            }
            Type::Array(_, _) => instr.push(IrInstr::Zero(var)),
            Type::Custom(_) => {
                unimplemented!()
            }
        }
        Ok(instr)
    }

    /// `결과는 0이에요.`: adds the variable to `scope`; on a name already declared, without
    /// `고정된`, gives that variable a new value
    fn convert_init(
        &mut self,
        scope: &mut Scope,
        init: &'a Init,
        span: Span,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        if !init.constant && scope.find_variable(&init.name).is_some() {
            return self.convert_assign(scope, &init.name, &init.value, span, ir_func);
        }
        let ty = match self.get_type(&init.value, scope)? {
            // `없음은 빈 주소예요.`: an address to nothing, the void* of C
            Type::Null => Type::Address(Box::new(Type::Null)),
            ty => ty,
        };
        let mut instrs: Vec<IrInstr> = vec![];
        let src = self.convert_expr(&init.value, scope, ir_func, &mut instrs)?;

        let var = ir_func.new_var(ty.clone());

        let variable = Variable {
            var_id: var.clone(),
            ty,
            constant: init.constant,
        };
        scope.declare(&init.name, variable, span)?;
        instrs.push(IrInstr::Copy { dest: var, src });
        Ok(instrs)
    }

    /// `결과는 (결과 + 1)이에요.` on `target`, a variable of `scope`
    fn convert_assign(
        &mut self,
        scope: &Scope,
        target: &str,
        value: &Expr,
        span: Span,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        let var = scope
            .find_variable(target)
            .expect("convert_init reassigns only a declared variable");
        if var.constant {
            let kind = ConvertErrorKind::AssignToConstant(target.to_string());
            return Err(ConvertError::new(kind, span));
        }

        let mut instrs: Vec<IrInstr> = vec![];
        let src = self.convert_expr(value, scope, ir_func, &mut instrs)?;
        let assign_value_ty = self.get_type(value, scope)?;

        if !assign_value_ty.fits(value, &var.ty) {
            if let Some(err) = assign_value_ty.range_error(value, &var.ty) {
                return Err(err);
            }
            let kind = ConvertErrorKind::WrongAssignType {
                name: target.to_string(),
                expected: var.ty.source_name(),
                found: assign_value_ty.source_name(),
            };
            return Err(ConvertError::new(kind, span));
        }
        let src = self.fit_operand(src, &var.ty, ir_func, &mut instrs);
        instrs.push(IrInstr::Copy {
            dest: var.var_id.clone(),
            src,
        });
        Ok(instrs)
    }

    /// `… 반환해요.`
    fn convert_return(
        &mut self,
        scope: &Scope,
        value: &'a Expr,
        span: Span,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        let ret_ty = self.get_type(value, scope)?;
        let Some(fnc) = scope.function() else {
            let kind = ConvertErrorKind::ReturnWithoutType("".to_string());
            return Err(ConvertError::new(kind, span));
        };
        let Some(decl_ret_ty) = &fnc.return_type else {
            let kind = ConvertErrorKind::ReturnWithoutType(fnc.name.clone());
            return Err(ConvertError::new(kind, span));
        };
        if !ret_ty.fits(value, decl_ret_ty) {
            if let Some(err) = ret_ty.range_error(value, decl_ret_ty) {
                return Err(err);
            }
            let kind = ConvertErrorKind::WrongReturnType {
                expected: decl_ret_ty.source_name(),
                found: ret_ty.source_name(),
            };
            return Err(ConvertError::new(kind, span));
        }
        let mut instrs: Vec<IrInstr> = vec![];
        let value = self.convert_expr(value, scope, ir_func, &mut instrs)?;
        let value = self.fit_operand(value, decl_ret_ty, ir_func, &mut instrs);
        instrs.push(IrInstr::Return(value));
        Ok(instrs)
    }

    /// `… printf해요.`: a call whose result is unused
    fn convert_call(
        &mut self,
        scope: &Scope,
        call: &'a Expr,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        let mut instrs: Vec<IrInstr> = vec![];

        match &call.kind {
            // Alone, a call may return nothing
            ExprKind::Call { verb, args } => {
                let res: Callee = self.resolve_call(verb, args, scope, call.span)?;
                match res {
                    Callee::Function(f) => {
                        let operands = self.convert_args(args, scope, ir_func, &mut instrs)?;
                        let op = IrInstr::Call {
                            dest: None,
                            symbol: f.mangled_name.clone(),
                            args: self.fit_args(operands, f, ir_func, &mut instrs),
                        };
                        instrs.push(op);
                    }
                    Callee::Cast(_) => {
                        let kind = ConvertErrorKind::CastAlone;
                        return Err(ConvertError::new(kind, call.span));
                    }
                }
            }
            _ => {
                self.get_type(call, scope)?;
            }
        }
        Ok(instrs)
    }

    /// TODO !!!
    /// `만약 … { … } 아니면 { … }`
    fn convert_if(
        &mut self,
        parent: &Scope,
        if_statement: &'a If,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        let mut cond_instrs = Vec::new();
        let cond = self.convert_cond(&if_statement.condition, parent, ir_func, &mut cond_instrs)?;
        let (otherwise_label, end_label) = parent.generate_labels("condition", "otherwise");

        let if_not_label = if if_statement.otherwise.is_some() {
            &otherwise_label
        } else {
            &end_label
        };

        cond_instrs.push(IrInstr::JumpIfNot {
            cond,
            target: ir_func.label_id(if_not_label),
        });
        // convert the block
        let mut block_instr = self.convert_block(&if_statement.then, parent, ir_func)?;

        if let Some(otherwise_block) = &if_statement.otherwise {
            block_instr.push(IrInstr::Jump(ir_func.label_id(&end_label)));
            block_instr.push(IrInstr::Label(ir_func.label_id(&otherwise_label)));
            let mut instr = self.convert_block(otherwise_block, parent, ir_func)?;
            block_instr.append(&mut instr);
        }
        block_instr.push(IrInstr::Label(ir_func.label_id(&end_label)));
        cond_instrs.append(&mut block_instr);
        Ok(cond_instrs)
    }

    /// `그만해요`
    fn convert_break(
        &self,
        scope: &Scope,
        span: Span,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        // The end of the innermost loop: the same name gives the Label its loop places
        if let Some(loop_labels) = scope.in_loop() {
            let end = ir_func.label_id(&loop_labels.label_end);
            return Ok(vec![IrInstr::Jump(end)]);
        }
        Err(ConvertError::new(ConvertErrorKind::BreakOutOfLoop, span))
    }

    /// `넘어가요`
    fn convert_continue(
        &self,
        scope: &Scope,
        span: Span,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        // The start of the innermost loop: the same name gives the Label its loop places; the
        // start of a 세면서 is its increment
        if let Some(loop_labels) = scope.in_loop() {
            let start = ir_func.label_id(&loop_labels.label_start);
            return Ok(vec![IrInstr::Jump(start)]);
        }
        Err(ConvertError::new(ConvertErrorKind::ContinueOutOfLoop, span))
    }

    /// `[위치]는 20이에요.`, `가[2]는 20이에요.`: writes `value` at `place`, if its type fits
    fn convert_store(
        &mut self,
        scope: &Scope,
        place: &Expr,
        value: &Expr,
        span: Span,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        let mut instrs: Vec<IrInstr> = vec![];
        let (addr, pointed) = self.place_address(place, scope, ir_func, &mut instrs)?;
        let value_ty = self.get_type(value, scope)?;
        if !value_ty.fits(value, &pointed) {
            if let Some(err) = value_ty.range_error(value, &pointed) {
                return Err(err);
            }
            let kind = ConvertErrorKind::WrongAssignType {
                name: place.to_string(),
                expected: pointed.source_name(),
                found: value_ty.source_name(),
            };
            return Err(ConvertError::new(kind, span));
        }
        let value = self.convert_expr(value, scope, ir_func, &mut instrs)?;
        let value = self.fit_operand(value, &pointed, ir_func, &mut instrs);
        instrs.push(IrInstr::Store { addr, value });
        Ok(instrs)
    }

    /// Checks `block` in its own scope, which starts with the variables of `scope` (the
    /// parameters, the variable of a `세면서`); its variables get their id from `ir_func`
    pub(super) fn convert_block(
        &mut self,
        block: &'a [Statement],
        scope: &Scope,
        ir_func: &mut IrFunc,
    ) -> Result<Vec<IrInstr>, ConvertError> {
        let mut new_scope = Scope::new(BlockKind::Block, Some(scope));
        let mut instructions: Vec<IrInstr> = vec![];

        for statement in block {
            instructions.push(IrInstr::Comment(source_line(statement)));
            let mut new_inst = match &statement.kind {
                StatementKind::Store { place, value } => {
                    self.convert_store(&new_scope, place, value, statement.span, ir_func)?
                }
                StatementKind::Declare(declare) => {
                    self.convert_declare(&mut new_scope, declare, statement.span, ir_func)?
                }
                StatementKind::Init(init) => {
                    self.convert_init(&mut new_scope, init, statement.span, ir_func)?
                }
                StatementKind::Return(value) => {
                    self.convert_return(&new_scope, value, statement.span, ir_func)?
                }
                StatementKind::Call(call) => self.convert_call(&new_scope, call, ir_func)?,
                StatementKind::If(if_statement) => {
                    self.convert_if(&new_scope, if_statement, ir_func)?
                }
                StatementKind::While(while_loop) => {
                    self.convert_while_loop(&new_scope, while_loop, ir_func)?
                }
                StatementKind::For(for_loop) => {
                    self.convert_for_loop(&new_scope, for_loop, statement.span, ir_func)?
                }
                StatementKind::Break => self.convert_break(&new_scope, statement.span, ir_func)?,
                StatementKind::Continue => {
                    self.convert_continue(&new_scope, statement.span, ir_func)?
                }
            };
            instructions.append(&mut new_inst);
        }
        Ok(instructions)
    }
}

/// The first line of `statement` as the AST shows it, without its blocks: the comment above
/// its instructions
fn source_line(statement: &Statement) -> String {
    match &statement.kind {
        StatementKind::Declare(Declare { name, ty }) => format!("let {name}: {ty}"),
        StatementKind::Init(Init {
            name,
            value,
            constant,
        }) => format!(
            "{} {name} = {value}",
            if *constant { "const" } else { "let" }
        ),
        StatementKind::Return(value) => format!("return {value}"),
        StatementKind::Call(call) => call.to_string(),
        StatementKind::If(If { condition, .. }) => format!("if {condition}"),
        StatementKind::While(While { condition, .. }) => format!("while {condition}"),
        StatementKind::For(For {
            variable,
            from,
            until,
            ..
        }) => format!("for {variable} in {from}..{until}"),
        StatementKind::Break => "break".to_string(),
        StatementKind::Continue => "continue".to_string(),
        StatementKind::Store { place, value } => format!("store {value} in {place}"),
    }
}
