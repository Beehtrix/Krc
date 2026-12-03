use super::generation::Context;
use super::instructions::{
    generate_cast, generate_copy, generate_load, generate_store, generate_zero,
};
use crate::converter::ir::structs::{Operand as IrOp, VarId};
use crate::elf::instructions::register::{RAX, RCX, RDI};
use crate::elf::instructions::{
    BinOp, ExtendOp, Instruction, Operand as ElfOper, Prefix, Size, StringOp,
};
use crate::parser::postparser::structs::Type;

/// No program can declare this type before #20: `부호 없는 짧은 정수` to `정수`, extended with zeros
#[test]
fn four_byte_unsigned_is_zero_extended() {
    let ctx = Context {
        return_type: None,
        offsets: vec![8, 16],
        data_names: &[],
        float_names: &[],
        floats: &[],
        labels: vec![],
    };
    let unsigned = Type::Int {
        short: true,
        unsigned: true,
    };
    let long = Type::Int {
        short: false,
        unsigned: false,
    };
    let src = IrOp::Var(VarId::new(1, unsigned));
    let instrs = generate_cast(&VarId::new(0, long), &src, &ctx);
    let signed = instrs.iter().any(|instr| {
        matches!(
            instr,
            Instruction::Extend {
                op: ExtendOp::Movsxd,
                ..
            }
        )
    });
    assert!(!signed, "movsxd extends the sign: {instrs:?}");
}

/// The whole array is cleared, from its lowest address: rcx holds its size in bytes, not its length
#[test]
fn zero_of_an_array_covers_all_its_bytes() {
    let ctx = Context {
        return_type: None,
        offsets: vec![24],
        data_names: &[],
        float_names: &[],
        floats: &[],
        labels: vec![],
    };
    let element = Type::Int {
        short: false,
        unsigned: false,
    };
    let dest = VarId::new(0, Type::Array(Box::new(element), 3));
    let instrs = generate_zero(&dest, &ctx);

    assert!(
        matches!(&instrs[0], Instruction::Lea { dst, src: ElfOper::MemoryAddress(_), .. } if *dst == RDI),
        "{instrs:?}"
    );
    assert!(
        matches!(&instrs[1], Instruction::Binary { op: BinOp::Mov, dst: ElfOper::Reg(r), src: ElfOper::Imm(24), .. } if *r == RCX),
        "{instrs:?}"
    );
    assert!(
        matches!(&instrs[2], Instruction::Binary { op: BinOp::Mov, dst: ElfOper::Reg(r), src: ElfOper::Imm(0), .. } if *r == RAX),
        "{instrs:?}"
    );
    let Instruction::Prefix { prefix, ins } = &instrs[3] else {
        panic!("{instrs:?}")
    };
    assert!(matches!(prefix[..], [Prefix::Rep]));
    assert!(matches!(
        **ins,
        Instruction::String {
            op: StringOp::Stos,
            size: Some(Size::U8)
        }
    ));
}

/// Variables 0 and 1 at `[rbp - 8]` and `[rbp - 16]`
fn two_vars() -> Context<'static> {
    Context {
        return_type: None,
        offsets: vec![8, 16],
        data_names: &[],
        float_names: &[],
        floats: &[],
        labels: vec![],
    }
}

const SHORT_INT: Type = Type::Int {
    short: true,
    unsigned: false,
};

fn address_of(ty: Type) -> Type {
    Type::Address(Box::new(ty))
}

/// `[rcx]`, the place the address was loaded into
fn is_rcx(op: &ElfOper) -> bool {
    matches!(op, ElfOper::MemoryAddress(mem) if mem.base == Some(RCX) && mem.index.is_none())
}

/// The address itself is 8 bytes, the 짧은 정수 it points to only 4: its neighbour stays intact
#[test]
fn store_through_a_short_int_address_writes_4_bytes() {
    let addr = IrOp::Var(VarId::new(0, address_of(SHORT_INT)));
    let instrs = generate_store(&addr, &IrOp::Int(7, false, false), &two_vars());

    assert!(
        matches!(&instrs[0], Instruction::Binary { op: BinOp::Mov, dst: ElfOper::Reg(r), size: Some(Size::U64), .. } if *r == RCX),
        "{instrs:?}"
    );
    let Some(Instruction::Binary {
        op: BinOp::Mov,
        dst,
        src: ElfOper::Reg(r),
        size,
    }) = instrs.last()
    else {
        panic!("{instrs:?}")
    };
    assert!(is_rcx(dst) && *r == RAX, "{instrs:?}");
    assert_eq!(*size, Some(Size::U32));
}

#[test]
fn load_through_a_short_int_address_reads_4_bytes() {
    let addr = IrOp::Var(VarId::new(0, address_of(SHORT_INT)));
    let instrs = generate_load(&addr, &VarId::new(1, SHORT_INT), &two_vars());

    assert!(
        matches!(&instrs[0], Instruction::Binary { op: BinOp::Mov, dst: ElfOper::Reg(r), size: Some(Size::U64), .. } if *r == RCX),
        "{instrs:?}"
    );
    let Instruction::Binary {
        op: BinOp::Mov,
        dst: ElfOper::Reg(r),
        src,
        size,
    } = &instrs[1]
    else {
        panic!("{instrs:?}")
    };
    assert!(*r == RAX && is_rcx(src), "{instrs:?}");
    assert_eq!(*size, Some(Size::U32));
    assert!(
        matches!(&instrs[2], Instruction::Binary { op: BinOp::Mov, dst: ElfOper::MemoryAddress(_), src: ElfOper::Reg(r), size: Some(Size::U32) } if *r == RAX),
        "{instrs:?}"
    );
}

/// `[[pp]]`: the inner Load gives an address, loaded on 8 bytes like any address
#[test]
fn load_through_an_address_of_address_reads_8_bytes() {
    let int = Type::Int {
        short: false,
        unsigned: false,
    };
    let addr = IrOp::Var(VarId::new(0, address_of(address_of(int.clone()))));
    let instrs = generate_load(&addr, &VarId::new(1, address_of(int)), &two_vars());
    assert!(
        matches!(
            &instrs[1],
            Instruction::Binary {
                size: Some(Size::U64),
                ..
            }
        ),
        "{instrs:?}"
    );
}

/// The converter copies an array only from a variable: any other source is refused where it is
/// met, not by a `lea` on an immediate
#[test]
#[should_panic(expected = "the converter copies an array only from a variable")]
fn copy_of_an_array_from_a_non_variable_is_refused() {
    let ctx = Context {
        return_type: None,
        offsets: vec![24],
        data_names: &[],
        float_names: &[],
        floats: &[],
        labels: vec![],
    };
    let element = Type::Int {
        short: false,
        unsigned: false,
    };
    let dest = VarId::new(0, Type::Array(Box::new(element), 3));
    generate_copy(&dest, &IrOp::Int(0, false, false), &ctx);
}
