# #6: the IR names come from the issue. `&name`, `[address]` (read) and `[address]는 …` (write) run,
# see the programs of this spec; indexing (`name[i]`) parses but is a todo! in the post-parser.
IR=src/converter/ir/structs.rs
check "ir_load" source_has 'Load *\{' "$IR"
check "ir_store" source_has 'Store *\{' "$IR"
check "ir_addr_of" source_has 'AddrOf *\{' "$IR"
check "codegen_load" source_has 'Instr::Load' src/codegen
check "codegen_store" source_has 'Instr::Store' src/codegen
check "codegen_addr_of" source_has 'Instr::AddrOf' src/codegen
manual "Write the syntax of &name, [address] and name[i] in docs/LANGUAGE_DESIGN.md (nothing there yet)"
manual "Refuse & on what is no variable: (&5) passes the converter and panics in the codegen"
manual "Add a sample under sample/ that runs, with pointers and indexing"
