# #6: the IR names come from the issue. `@name`, `[address]` (read) and `[address]는 …` (write) run,
# see the programs of this spec; indexing (`name[i]`) parses but is a todo! in the post-parser.
IR=src/converter/ir/structs.rs
check "ir_load" source_has 'Load *\{' "$IR"
check "ir_store" source_has 'Store *\{' "$IR"
check "ir_addr_of" source_has 'AddrOf *\{' "$IR"
check "codegen_load" source_has 'Instr::Load' src/codegen
check "codegen_store" source_has 'Instr::Store' src/codegen
check "codegen_addr_of" source_has 'Instr::AddrOf' src/codegen
# docs/LANGUAGE_DESIGN.md, "Addresses and arrays": the syntax of @name, [address] and name[i]
# sample/23_pointers.kr: (@수), [위치], an address indexed on the stack and on the heap
