use sodigy_bytecode::{
    Bytecode,
    ExprHash,
    GlobalLabel,
    InternedValue,
    LocalLabel,
    Memory,
    SSA,
    Value,
};
use sodigy_mir::Intrinsic;
use sodigy_object_file::{
    BasicBlock,
    Code,
    Entry,
    ObjectFile,
    Terminator,
};
use sodigy_span::SpanHash;
use std::collections::HashMap;
use std::fmt;

mod crates;
mod inspect;
mod session;

pub use crates::lower_to_crates;
use inspect::{BasicBlocksInspection, Shape, inspect_basic_blocks};
use session::Session;

pub struct RustModule {
    pub prefix: String,
    pub funcs: Vec<RustFunc>,
    pub suffix: String,
}

impl fmt::Display for RustModule {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> Result<(), fmt::Error> {
        write!(
            fmt,
            "{}\n{}\n{}",
            self.prefix,
            self.funcs.iter().map(
                |f| f.to_string()
            ).collect::<Vec<_>>().join("\n\n"),
            self.suffix,
        )
    }
}

pub struct RustFunc {
    unsafe_fn: bool,
    unsafe_body: bool,
    name: String,
    params: String,
    return_type: String,
    body: String,
}

impl fmt::Display for RustFunc {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> Result<(), fmt::Error> {
        write!(
            fmt,
            "{}fn {}({}) -> {} {{{}\n{}\n{}}}",
            if self.unsafe_fn { "unsafe " } else { "" },
            self.name,
            self.params,
            self.return_type,
            if self.unsafe_body { " unsafe {" } else { "" },
            self.body,
            if self.unsafe_body { "}" } else { "" },
        )
    }
}

pub fn lower_to_single_module(mut object_file: ObjectFile) -> RustModule {
    let mut prefixes: Vec<String> = vec![];
    let mut funcs = vec![];

    for (hash, value) in object_file.data.drain() {
        funcs.push(lower_data(hash, value));
    }

    for (_, code) in object_file.code.drain() {
        funcs.push(lower_code(code));
    }

    funcs.sort_by_key(|f| f.name.clone());
    funcs.push(lower_main(object_file.entry));

    // It hinders my debugging...
    prefixes.push(String::from("#![allow(unused_unsafe)]"));
    prefixes.push(String::from("#![allow(unused_variables)]"));
    prefixes.push(String::from("#![allow(unused_mut)]"));

    // dependencies
    prefixes.push(RUNNER.to_string());
    prefixes.push(HEAP.to_string());
    prefixes.push(INT.to_string());

    RustModule {
        prefix: prefixes.join("\n"),
        funcs,
        suffix: String::new(),
    }
}

const RUNNER: &str = include_str!("../rust-runtime-src/run.rs");
const HEAP: &str = include_str!("../rust-runtime-src/heap.rs");
const INT: &str = include_str!("../rust-runtime-src/int.rs");

fn lower_main(entry: Entry) -> RustFunc {
    let mut body = vec![];

    match entry {
        Entry::Main(m) => {
            body.push(String::from(r#"        let mut heap = Heap::new();"#));
            body.push(format!(r#"        let c = CallResult::TailCallShort {{ f: c_{}, x0: 0, x1: 0 }};"#, m.hex(20)));
            body.push(String::from(r#"        match call(&mut heap, c) {
            CallResult::TailCallShort { .. } | CallResult::TailCallLong { .. } => unreachable!(),
            CallResult::Return(_) => std::process::ExitCode::SUCCESS,
            CallResult::Exit(n) => std::process::ExitCode::from(n as u8),
        }"#));
        },
        Entry::Asserts(asserts) => {
            body.push(String::from(r#"        let mut heap = Heap::new();
        let mut ever_failed = false;
        let mut pass_count = 0;
        let mut fail_count = 0;
        let samples: Vec<(&'static str, unsafe fn(&mut Heap, u32, u32) -> CallResult)> = vec!["#));

            for assert in asserts.iter() {
                body.push(format!("            ({:?}, c_{}),", assert.name, assert.label.hex(20)));
            }

            body.push(String::from(r#"        ];
        for (name, f) in samples {
            let c = CallResult::TailCallShort { f, x0: 0, x1: 0 };
            let fail = match call(&mut heap, c) {
                CallResult::TailCallShort { .. } | CallResult::TailCallLong { .. } => unreachable!(),
                CallResult::Return(_) | CallResult::Exit(0) => false,
                CallResult::Exit(_) => {
                    heap = Heap::new();
                    ever_failed = true;
                    true
                },
            };

            if fail { fail_count += 1; } else { pass_count += 1; }

            println!("assertion `{name}`: {}", if fail { "fail" } else { "pass" });
        }

        println!("Ran {} assertions, {pass_count} passed and {fail_count} failed.", pass_count + fail_count);

        if ever_failed {
            std::process::ExitCode::from(22)
        } else {
            std::process::ExitCode::SUCCESS
        }"#,
            ));
        },
        Entry::NoEntry => unreachable!(),
    }

    let body = body.join("\n");
    let body = format!("    unsafe {{\n{body}\n    }}");

    RustFunc {
        unsafe_fn: false,
        unsafe_body: true,
        name: String::from("main"),
        params: String::new(),
        return_type: String::from("std::process::ExitCode"),
        body,
    }
}

fn lower_data(hash: ExprHash, value: Value) -> RustFunc {
    let name = format!("d_{}", hash.hex(20));
    let mut body = vec![];

    body.push(format!("    match heap.global_values.get(&0x{}) {{", hash.hex(20)));
    body.push(format!("        Some(ptr) => *ptr,"));
    body.push(format!("        None => {{"));

    // I want to allocate everything at once.
    let mut simulated_heap = vec![];
    simulate_heap(&value, None, &mut simulated_heap, &mut 0);

    // `simulated_heap` may have multiple blocks.
    // If you can find multiple `HeapValue::Header { .. }` in `simulated_heap`, that means there are multiple blocks.
    // If there are multiple blocks, it first allocs a large enough block that can hold the blocks and split them
    // manually (e.g. inserting header and ref_count) as if the blocks are from independent allocs.
    assert!(simulated_heap.len() % 5 == 0);
    let (alloc_full, alloc_size) = alloc(simulated_heap.len() - 2);
    let mut ptr_map: HashMap<BlockId, usize> = HashMap::new();
    body.push(format!("            let ptr = {alloc_full};"));

    // If the first block's size is smaller than `simulated_heap`, that means there are multiple
    // blocks in the `simulated_heap`.
    if let Some(first_block_size) = simulated_heap[0].get_header_size() && first_block_size + 2 != simulated_heap.len() as u32 {
        body.push(format!("            *heap.data.get_unchecked_mut(ptr - 2) = 0x{:x};", 0x8000_0000 | first_block_size));

        // The pointer should point to 2 scalars after the header and there are 2 additional scalars in `simulated_heap`'s head... so the index is correct!
        for (i, value) in simulated_heap.iter().enumerate() {
            if let HeapValue::Header { id: Some(ptr), .. } = value {
                ptr_map.insert(*ptr, i);
            }
        }
    }

    body.push(format!("            *heap.data.get_unchecked_mut(ptr - 1) = 1;"));

    for (i, value) in simulated_heap.iter().skip(2).enumerate() {
        let index = format!("ptr{}", if i == 0 { String::new() } else { format!(" + {i}") });
        match value {
            HeapValue::Header { size, .. } => {
                body.push(format!("            *heap.data.get_unchecked_mut({index}) = 0x{:x};", 0x8000_0000 | size));
            },
            HeapValue::RefCount => {
                body.push(format!("            *heap.data.get_unchecked_mut({index}) = 1;"));
            },
            HeapValue::Scalar(n) => {
                body.push(format!("            *heap.data.get_unchecked_mut({index}) = 0x{n:x};"));
            },
            HeapValue::FuncPointer(_) => todo!(),
            HeapValue::Ptr(id) => {
                body.push(format!("            *heap.data.get_unchecked_mut({index}) = ptr as u32 + {};", ptr_map.get(id).unwrap()));
            },
        }
    }

    for (size, index) in calc_free_blocks(simulated_heap.len()) {
        // header
        body.push(format!("            *heap.data.get_unchecked_mut(ptr + {index}) = 0x{:x};", size - 2));

        // ref_count
        // We have to do this because there maybe garbage values from previous uses.
        body.push(format!("            *heap.data.get_unchecked_mut(ptr + {}) = 0;", index + 1));
    }

    body.push(format!("            heap.global_values.insert(0x{}, ptr as u32);", hash.hex(20)));
    body.push(format!("            ptr as u32"));
    body.push(format!("        }},"));
    body.push(format!("    }}"));

    let body = body.join("\n");
    RustFunc {
        unsafe_fn: true,
        unsafe_body: true,
        name,
        params: String::from("heap: &mut Heap"),
        return_type: String::from("u32"),
        body,
    }
}

fn lower_code(mut code: Code) -> RustFunc {
    let inspection = inspect_basic_blocks(code.label, &code.basic_blocks);
    let mut session = Session::from_inspection(&inspection);
    let name = format!("c_{}", code.label.hex(20));
    let param_count = code.params.unwrap_or(0);
    let params = match (param_count, inspection.has_recursion) {
        (0, _) => "heap: &mut Heap, _: u32, _: u32",
        (1, false) => "heap: &mut Heap, x0: u32, _: u32",
        (1, true) => "heap: &mut Heap, mut x0: u32, _: u32",
        (2, false) => "heap: &mut Heap, x0: u32, x1: u32",
        (2, true) => "heap: &mut Heap, mut x0: u32, mut x1: u32",
        (_, false) => "heap: &mut Heap, x0: u32, x1: u32, xs: Vec<u32>",
        (_, true) => "heap: &mut Heap, mut x0: u32, mut x1: u32, xs: Vec<u32>",
    };
    let mut body: Vec<String> = vec![];

    if param_count > 2 {
        for i in 2..param_count {
            body.push(format!(
                "    let {}x{i}: u32 = *xs.get_unchecked({});",
                if inspection.has_recursion { "mut " } else { "" },
                i - 2,
            ));
        }
    }

    let mut globals: Vec<String> = session.global_ssa.iter().filter(
        |i| i.to_u32() >= param_count as u32
    ).map(
        |i| format!("x{}", i.to_u32())
    ).chain(
        session.phi.iter().map(
            |(_, pair)| phi_register(*pair)
        )
    ).collect();

    globals.sort();
    globals.dedup();

    for global in globals.iter() {
        body.push(format!("    let mut {global}: u32 = 0;"));
    }

    match inspection.shape {
        // no-recursion: { stmts; }
        // with-recursion: loop { stmts; }  # tail-call to self will continue the loop
        Shape::Single => {
            let basic_block = code.basic_blocks.get(&LocalLabel::start()).unwrap();
            let indent = if inspection.has_recursion {
                body.push(String::from("    loop {"));
                8
            } else {
                4
            };

            lower_basic_block(code.label, inspection.shape, basic_block, true, indent, &mut session, &mut body);

            if inspection.has_recursion {
                body.push(String::from("    }"));
            }
        },
        // no-recursion: { stmts; if cond { stmts; } else { stmts; } }
        // with-recursion: loop { stmts; if cond { stmts; } else { stmts; } }
        Shape::Triple => {
            let indent = if inspection.has_recursion {
                body.push(String::from("    loop {"));
                8
            } else {
                4
            };

            let init_block = code.basic_blocks.get(&LocalLabel::start()).unwrap();
            let Terminator::JumpIf { value: cond, t, f } = &init_block.terminator else { unreachable!() };
            lower_basic_block(code.label, inspection.shape, init_block, false, indent, &mut session, &mut body);
            body.push(format!("{}if {} == 0 {{", " ".repeat(indent), to_rvalue(&Memory::SSA(*cond), &session)));

            let false_block = code.basic_blocks.get(f).unwrap();
            lower_basic_block(code.label, inspection.shape, false_block, true, indent + 4, &mut session, &mut body);
            body.push(format!("{}}} else {{", " ".repeat(indent)));

            let true_block = code.basic_blocks.get(t).unwrap();
            lower_basic_block(code.label, inspection.shape, true_block, true, indent + 4, &mut session, &mut body);
            body.push(format!("{}}}", " ".repeat(indent)));

            if inspection.has_recursion {
                body.push(String::from("    }"));
            }
        },
        // TODO: if there's no recursion, the initial basic block doesn't have to be in the loop!!
        Shape::Multi => {  // { let mut label = 0; loop { match label { 0 => { stmts; }, .. } } }
            body.push(format!("    let mut label = {};", LocalLabel::start().index()));
            body.push(String::from("    loop {"));
            body.push(String::from("        match label {"));

            // sort these for deterministic output!
            let mut basic_blocks: Vec<(LocalLabel, BasicBlock)> = code.basic_blocks.drain().collect();
            basic_blocks.sort_by_key(|(l, _)| *l);

            for (i, (label, basic_block)) in basic_blocks.iter().enumerate() {
                if i == basic_blocks.len() - 1 {
                    body.push(String::from("            _ => {"));
                } else {
                    body.push(format!("            {} => {{", label.index()));
                }

                lower_basic_block(code.label, inspection.shape, basic_block, true, 16, &mut session, &mut body);
                body.push(String::from("            },"));
            }

            body.push(String::from("        }"));  // match
            body.push(String::from("    }"));  // loop
        },
    }

    let body = body.join("\n");
    RustFunc {
        unsafe_fn: true,
        unsafe_body: true,
        name,
        params: params.to_string(),
        return_type: String::from("CallResult"),
        body,
    }
}

fn lower_basic_block(
    func: GlobalLabel,
    func_shape: Shape,
    basic_block: &BasicBlock,
    lower_terminator_flag: bool,
    indent: usize,
    session: &mut Session,
    lines: &mut Vec<String>,
) {
    let mut early_return = false;

    for code in basic_block.code.iter() {
        lower_bytecode(code, indent, session, lines, &mut early_return);
    }

    if early_return {
        return;
    }

    if lower_terminator_flag {
        lower_terminator(func, func_shape, &basic_block.terminator, indent, session, lines);
    }
}

fn lower_terminator(
    func: GlobalLabel,
    func_shape: Shape,
    terminator: &Terminator,
    indent: usize,
    session: &Session,
    lines: &mut Vec<String>,
) {
    let indent_s = " ".repeat(indent);

    match terminator {
        Terminator::Jump(n) => {
            lines.push(format!("{indent_s}label = {};", n.index()));
        },
        Terminator::TailCall { func: target, args } if *target == func => {
            for (i, arg) in args.iter().enumerate() {
                if arg.to_u32() as usize != i {
                    lines.push(format!("{indent_s}{} = {};", to_lvalue(&Memory::SSA(SSA::from_u32(i as u32)), session), to_rvalue(&Memory::SSA(*arg), session)));
                }
            }

            if func_shape == Shape::Multi {
                lines.push(format!("{indent_s}label = 0;"));
            }
        },
        Terminator::TailCall { func, args } => {
            if args.len() < 3 {
                lines.push(format!(
                    "{indent_s}return CallResult::TailCallShort {{ f: c_{}, x0: {}, x1: {} }};",
                    func.hex(20),
                    args.get(0).map(|i| to_rvalue(&Memory::SSA(*i), session)).unwrap_or_else(|| String::from("0")),
                    args.get(1).map(|i| to_rvalue(&Memory::SSA(*i), session)).unwrap_or_else(|| String::from("0")),
                ));
            }

            else {
                lines.push(format!(
                    "{indent_s}return CallResult::TailCallLong {{ f: c_{}, x0: {}, x1: {}, xs: vec![{}] }};",
                    func.hex(20),
                    to_rvalue(&Memory::SSA(args[0]), session),
                    to_rvalue(&Memory::SSA(args[1]), session),
                    args[2..].iter().map(|i| to_rvalue(&Memory::SSA(*i), session)).collect::<Vec<_>>().join(", "),
                ));
            }
        },
        Terminator::TailCallDynamic { .. } => todo!(),
        Terminator::JumpIf { value, t, f } => {
            lines.push(format!(
                "{indent_s}label = if {} == 0 {{ {} }} else {{ {} }};",
                to_rvalue(&Memory::SSA(*value), session),
                f.index(),
                t.index(),
            ));
        },
        Terminator::TryInitGlobal { global, label } => {
            lines.push(format!(
                "{indent_s}if !heap.global_values.contains_key(&0x{}) {{ c_{}(heap, 0, 0); }}\n{indent_s}label = {};",
                global.hex(20),
                global.hex(20),
                label.index(),
            ));
        },
        Terminator::Return(src) => {
            lines.push(format!("{indent_s}return CallResult::Return({});", to_rvalue(&Memory::SSA(*src), session)));
        },
    }
}

fn lower_bytecode(
    bytecode: &Bytecode,
    indent: usize,
    session: &mut Session,
    lines: &mut Vec<String>,
    early_return: &mut bool,
) {
    if *early_return {
        return;
    }

    let indent_s = " ".repeat(indent);

    match bytecode {
        Bytecode::Const { value, dst, .. } => match value {
            InternedValue::Interned(h) => {
                lines.push(format!("{indent_s}{} = d_{}(heap);", to_lvalue(dst, session), h.hex(20)));
            },
            InternedValue::Scalar(n) => {
                lines.push(format!("{indent_s}{} = {n};", to_lvalue(dst, session)));
            },
            InternedValue::FuncPointer(_) => {
                lines.push(format!(r#"{indent_s}{} = todo!("func-pointer");"#, to_lvalue(dst, session)));
            },
        },
        Bytecode::Move { src, dst } => {
            lines.push(format!("{indent_s}{} = {};", to_lvalue(dst, session), to_rvalue(src, session)));
        },
        Bytecode::Phi { pair, dst } => {
            lines.push(format!(
                "{indent_s}{} = {};",
                to_lvalue(dst, session),
                phi_register(*pair),
            ));
        },
        Bytecode::Jump(_) => unreachable!(),
        Bytecode::Call { args, dst, .. } |
        Bytecode::CallDynamic { args, dst, .. } => {
            let Some(dst) = dst else { unreachable!() };
            let f = match bytecode {
                Bytecode::Call { func, .. } => format!("c_{}", func.hex(20)),
                Bytecode::CallDynamic { func, .. } => format!(r#"todo!("call-dynamic-func-pointer")"#),
                _ => unreachable!(),
            };

            if args.len() < 3 {
                lines.push(format!(
                    "{indent_s}let c = CallResult::TailCallShort {{ f: {f}, x0: {}, x1: {} }};",
                    args.get(0).map(|i| to_rvalue(&Memory::SSA(*i), session)).unwrap_or_else(|| String::from("0")),
                    args.get(1).map(|i| to_rvalue(&Memory::SSA(*i), session)).unwrap_or_else(|| String::from("0")),
                ));
            }

            else {
                lines.push(format!(
                    "{indent_s}let c = CallResult::TailCallLong {{ f: {f}, x0: {}, x1: {}, xs: vec![{}] }};",
                    to_rvalue(&Memory::SSA(args[0]), session),
                    to_rvalue(&Memory::SSA(args[1]), session),
                    args[2..].iter().map(|i| to_rvalue(&Memory::SSA(*i), session)).collect::<Vec<_>>().join(", "),
                ));
            }

            lines.push(format!("{indent_s}{} = match call(heap, c) {{", to_lvalue(dst, session)));
            lines.push(format!("{indent_s}    CallResult::Return(n) => n,"));
            lines.push(format!("{indent_s}    CallResult::Exit(n) => {{ return CallResult::Exit(n); }},"));
            lines.push(format!("{indent_s}    _ => std::hint::unreachable_unchecked(),"));
            lines.push(format!("{indent_s}}};"));
        },
        Bytecode::JumpIf { .. } => unreachable!(),
        Bytecode::TryInitGlobal { .. } => unreachable!(),
        Bytecode::LoadGlobal { src, dst } => {
            lines.push(format!("{indent_s}{} = *heap.global_values.get(&0x{}).unwrap();", to_lvalue(&Memory::SSA(*dst), session), src.hex(20)));
        },
        Bytecode::StoreGlobal { src, dst } => {
            lines.push(format!("{indent_s}heap.global_values.insert(0x{}, {});", dst.hex(20), to_rvalue(&Memory::SSA(*src), session)));
        },
        Bytecode::Label(_) => unreachable!(),
        Bytecode::Return(_) => unreachable!(),
        Bytecode::Update { src, size, index, value, dst } => {
            lines.push(format!("{indent_s}let old_tuple = {};", to_rvalue(&Memory::SSA(*src), session)));
            lines.push(format!("{indent_s}let new_tuple = {};", alloc(*size).0));

            for i in 0..*size {
                if i == *index {
                    continue;
                }

                lines.push(format!(
                    "{indent_s}*heap.data.get_unchecked_mut(new_tuple{}) = *heap.data.get_unchecked(old_tuple as usize{});",
                    if i == 0 { String::new() } else { format!(" + {i}") },
                    if i == 0 { String::new() } else { format!(" + {i}") },
                ));
            }

            lines.push(format!(
                "{indent_s}*heap.data.get_unchecked_mut(new_tuple{}) = {};",
                if *index == 0 { String::new() } else { format!(" + {index}") },
                to_rvalue(&Memory::SSA(*value), session),
            ));
            lines.push(format!("{indent_s}{} = new_tuple as u32;", to_lvalue(dst, session)));
        },
        Bytecode::Intrinsic { intrinsic, args, dst, .. } => match intrinsic {
            Intrinsic::NegInt |
            Intrinsic::NotInt => {
                let func = match intrinsic {
                    Intrinsic::NegInt => "neg_bi",
                    Intrinsic::NotInt => "not_bi",
                    _ => unreachable!(),
                };
                lines.push(format!("{indent_s}let (is_neg, nums) = heap.inspect_int({});", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}let (is_neg, nums) = {func}(is_neg, nums);"));
                lines.push(format!("{indent_s}{} = heap.alloc_int(is_neg, &nums);", to_lvalue(dst, session)));
            },
            Intrinsic::AddInt |
            Intrinsic::SubInt |
            Intrinsic::MulInt |
            Intrinsic::DivInt |
            Intrinsic::RemInt |
            Intrinsic::BitAndInt |
            Intrinsic::BitOrInt |
            Intrinsic::XorInt => {
                let func = match intrinsic {
                    Intrinsic::AddInt => "add_bi",
                    Intrinsic::SubInt => "sub_bi",
                    Intrinsic::MulInt => "mul_bi",
                    Intrinsic::DivInt => "div_bi",
                    Intrinsic::RemInt => "rem_bi",
                    Intrinsic::BitAndInt => "and_bi",
                    Intrinsic::BitOrInt => "or_bi",
                    Intrinsic::XorInt => "xor_bi",
                    _ => unreachable!(),
                };
                lines.push(format!("{indent_s}let (lhs_is_neg, lhs_nums) = heap.inspect_int({});", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}let (rhs_is_neg, rhs_nums) = heap.inspect_int({});", to_rvalue(&Memory::SSA(args[1]), session)));
                lines.push(format!("{indent_s}let (is_neg, nums) = {func}(lhs_is_neg, lhs_nums, rhs_is_neg, rhs_nums);"));
                lines.push(format!("{indent_s}{} = heap.alloc_int(is_neg, &nums);", to_lvalue(dst, session)));
            },
            Intrinsic::LtInt |
            Intrinsic::EqInt |
            Intrinsic::GtInt => {
                let func = match intrinsic {
                    Intrinsic::LtInt => "lt_bi",
                    Intrinsic::EqInt => "eq_bi",
                    Intrinsic::GtInt => "gt_bi",
                    _ => unreachable!(),
                };
                lines.push(format!("{indent_s}let (lhs_is_neg, lhs_nums) = heap.inspect_int({});", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}let (rhs_is_neg, rhs_nums) = heap.inspect_int({});", to_rvalue(&Memory::SSA(args[1]), session)));

                // TODO: How can I guarantee that sodigy.Bool.True is always 1 and sodigy.Bool.False is always 0?
                lines.push(format!("{indent_s}{} = {func}(lhs_is_neg, lhs_nums, rhs_is_neg, rhs_nums) as u32;", to_lvalue(dst, session)));
            },
            Intrinsic::ShrInt | Intrinsic::ShlInt => {
                let func = match intrinsic {
                    Intrinsic::ShrInt => "shr_bi",
                    Intrinsic::ShlInt => "shl_bi",
                    _ => unreachable!(),
                };

                lines.push(format!("{indent_s}let (is_neg, lhs) = heap.inspect_int({});", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}let rhs = {};", to_rvalue(&Memory::SSA(args[1]), session)));
                lines.push(format!("{indent_s}let (is_neg, nums) = {func}(is_neg, lhs, rhs);"));
                lines.push(format!("{indent_s}{} = heap.alloc_int(is_neg, &nums);", to_lvalue(dst, session)));
            },
            Intrinsic::Ilog2Int => {
                lines.push(format!("{indent_s}let (_, nums) = heap.inspect_int({});", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}{} = ilog2_ubi(&nums);", to_lvalue(dst, session)));
            },
            Intrinsic::AddScalar => {
                lines.push(format!("{indent_s}{} = {} + {};", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::SubScalar => {
                lines.push(format!("{indent_s}{} = {} - {};", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::MulScalar => {
                lines.push(format!("{indent_s}{} = {} * {};", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::DivScalar => {
                lines.push(format!("{indent_s}{} = {} / {};", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::RemScalar => {
                lines.push(format!("{indent_s}{} = {} % {};", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::LtScalar => {
                lines.push(format!("{indent_s}{} = ({} < {}) as u32;", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::EqScalar => {
                lines.push(format!("{indent_s}{} = ({} == {}) as u32;", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::GtScalar => {
                lines.push(format!("{indent_s}{} = ({} > {}) as u32;", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::BitAndScalar => {
                lines.push(format!("{indent_s}{} = {} & {};", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::BitOrScalar => {
                lines.push(format!("{indent_s}{} = {} | {};", to_lvalue(dst, session), to_rvalue(&Memory::SSA(args[0]), session), to_rvalue(&Memory::SSA(args[1]), session)));
            },
            Intrinsic::ScalarToInt => {
                lines.push(format!("{indent_s}let int_ptr = {};", alloc(2).0));
                lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(int_ptr) = 1;"));
                lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(int_ptr + 1) = {};", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}{} = int_ptr as u32;", to_lvalue(dst, session)));
            },
            Intrinsic::IntToScalar => {
                lines.push(format!("{indent_s}let (_, nums) = heap.inspect_int({});", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}{} = *nums.get_unchecked(0);", to_lvalue(dst, session)));
            },
            Intrinsic::IndexList => {
                lines.push(format!("{indent_s}let slice_ptr = {} as usize;", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}let index = {} as usize;", to_rvalue(&Memory::SSA(args[1]), session)));
                lines.push(format!("{indent_s}let buffer_ptr = *heap.data.get_unchecked(slice_ptr) as usize;"));
                lines.push(format!("{indent_s}let start = *heap.data.get_unchecked(slice_ptr + 1) as usize;"));
                lines.push(format!("{indent_s}{} = *heap.data.get_unchecked(buffer_ptr + start + index + 1);", to_lvalue(dst, session)));
            },
            Intrinsic::LenList => {
                lines.push(format!("{indent_s}let slice_ptr = {} as usize;", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}{} = *heap.data.get_unchecked(slice_ptr + 2);", to_lvalue(dst, session)));
            },
            Intrinsic::SliceList => {
                lines.push(format!("{indent_s}let slice_ptr = {} as usize;", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}let slice_start = {};", to_rvalue(&Memory::SSA(args[1]), session)));
                lines.push(format!("{indent_s}let slice_end = {};", to_rvalue(&Memory::SSA(args[2]), session)));
                lines.push(format!("{indent_s}let buffer_ptr = *heap.data.get_unchecked(slice_ptr);"));
                lines.push(format!("{indent_s}let start = *heap.data.get_unchecked(slice_ptr + 1);"));
                lines.push(format!("{indent_s}let new_slice_ptr: usize = {};", alloc(3).0));
                lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(new_slice_ptr) = buffer_ptr;"));
                lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(new_slice_ptr + 1) = start + slice_start;"));
                lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(new_slice_ptr + 2) = slice_end - slice_start;"));
                lines.push(format!("{indent_s}{} = new_slice_ptr as u32;", to_lvalue(dst, session)));
            },
            Intrinsic::SliceRightList => {
                lines.push(format!("{indent_s}let slice_ptr = {} as usize;", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}let slice_start = {};", to_rvalue(&Memory::SSA(args[1]), session)));
                lines.push(format!("{indent_s}let buffer_ptr = *heap.data.get_unchecked(slice_ptr);"));
                lines.push(format!("{indent_s}let start = *heap.data.get_unchecked(slice_ptr + 1);"));
                lines.push(format!("{indent_s}let length = *heap.data.get_unchecked(slice_ptr + 2);"));
                lines.push(format!("{indent_s}let new_slice_ptr: usize = {};", alloc(3).0));
                lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(new_slice_ptr) = buffer_ptr;"));
                lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(new_slice_ptr + 1) = start + slice_start;"));
                lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(new_slice_ptr + 2) = length - slice_start;"));
                lines.push(format!("{indent_s}{} = new_slice_ptr as u32;", to_lvalue(dst, session)));
            },
            Intrinsic::AppendList => {
                lines.push(format!("{indent_s}{} = todo!(\"{intrinsic:?}\");", to_lvalue(dst, session)));
            },
            Intrinsic::PrependList => {
                lines.push(format!("{indent_s}{} = todo!(\"{intrinsic:?}\");", to_lvalue(dst, session)));
            },
            Intrinsic::Exit => {
                *early_return = true;
                lines.push(format!("{indent_s}return CallResult::Exit({} as u8);", to_rvalue(&Memory::SSA(args[0]), session)));
            },
            Intrinsic::Print | Intrinsic::EPrint | Intrinsic::Debug => {
                lines.push(format!("{indent_s}let chars_ptr = {} as usize;", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}let buffer_ptr = *heap.data.get_unchecked(chars_ptr) as usize;"));
                lines.push(format!("{indent_s}let start = *heap.data.get_unchecked(chars_ptr + 1) as usize;"));
                lines.push(format!("{indent_s}let length = *heap.data.get_unchecked(chars_ptr + 2) as usize;"));
                lines.push(format!("{indent_s}let chars = heap.data.get_unchecked((buffer_ptr + start)..(buffer_ptr + start + length));"));
                lines.push(format!("{indent_s}let chars = chars.iter().map(|ch| char::from_u32_unchecked(*ch)).collect::<String>();"));

                match intrinsic {
                    Intrinsic::Print | Intrinsic::Debug => {
                        lines.push(format!("{indent_s}print!(\"{{chars}}\");"));
                    },
                    Intrinsic::EPrint => {
                        lines.push(format!("{indent_s}eprint!(\"{{chars}}\");"));
                    },
                    _ => unreachable!(),
                }

                lines.push(format!("{indent_s}{} = 0;", to_lvalue(dst, session)));
            },
            Intrinsic::RandomInt => {
                lines.push(format!("{indent_s}{} = todo!(\"Intrinsic::RandomInt\");", to_lvalue(dst, session)));
            },
            Intrinsic::Sleep => {
                lines.push(format!("{indent_s}std::thread::sleep(std::time::Duration::from_millis({} as u64));", to_rvalue(&Memory::SSA(args[0]), session)));
                lines.push(format!("{indent_s}{} = 0;", to_lvalue(dst, session)));
            },
            Intrinsic::Nop0 | Intrinsic::Nop1 => {
                // Some bytecode might read the return value of this operation.
                // So the rust compiler won't let me compile this code if the result is not assigned.
                lines.push(format!("{indent_s}{} = 0;", to_lvalue(dst, session)));
            },
        },
        Bytecode::InitTuple { elements, dst, .. } => {
            lines.push(format!("{indent_s}{} = {} as u32;", to_lvalue(dst, session), alloc(*elements).0));
        },
        Bytecode::InitList { elements, dst, .. } => {
            lines.push(format!("{indent_s}let data_ptr = {};", alloc(elements + 1).0));
            lines.push(format!("{indent_s}let slice_ptr = {};", alloc(3).0));
            lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(slice_ptr) = data_ptr as u32;"));
            lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(slice_ptr + 1) = 0;"));
            lines.push(format!("{indent_s}*heap.data.get_unchecked_mut(slice_ptr + 2) = {elements};"));
            lines.push(format!("{indent_s}{} = slice_ptr as u32;", to_lvalue(dst, session)));

            if let Memory::SSA(dst) = dst {
                let data_ptr = session.alloc_data_ptr_index(*dst);
                lines.push(format!("{indent_s}let dp{data_ptr} = data_ptr;"));
            }
        },
        Bytecode::IncRefCount(m) => {
            lines.push(format!("{indent_s}heap.inc_rc({});", to_rvalue(m, session)));
        },
        Bytecode::DecRefCount(m) => {
            lines.push(format!("{indent_s}heap.dec_rc({});", to_rvalue(m, session)));
        },
        Bytecode::TryDrop(m, d) => {
            lines.push(format!("{indent_s}heap.try_drop({}, todo!());", to_rvalue(m, session)));
        },
        Bytecode::Breakpoint => todo!(),
    }
}

fn to_lvalue(memory: &Memory, session: &Session) -> String {
    match memory {
        Memory::SSA(i) => match session.phi.get(i) {
            Some(pair) => phi_register(*pair),
            None => if session.global_ssa.contains(i) {
                format!("x{}", i.to_u32())
            } else if session.unused_ssa.contains(i) {
                String::from("let _")
            } else {
                format!("let x{}: u32", i.to_u32())
            },
        },
        Memory::Heap { ptr, offset } => format!(
            "*heap.data.get_unchecked_mut({} as usize{})",
            to_rvalue(&Memory::SSA(*ptr), session),
            if *offset == 0 { String::new() } else { format!(" + {offset}") },
        ),
        Memory::List { ptr, offset } => match session.data_ptrs.get(ptr) {
            Some(d) => format!(
                "*heap.data.get_unchecked_mut(dp{d}{})",
                if *offset == 0 { String::new() } else { format!(" + {offset}") },
            ),
            None => unreachable!(),
        },
    }
}

fn to_rvalue(memory: &Memory, session: &Session) -> String {
    match memory {
        Memory::SSA(i) => match session.phi.get(i) {
            Some(pair) => phi_register(*pair),
            None => format!("x{}", i.to_u32()),
        },
        Memory::Heap { ptr, offset } => format!(
            "*heap.data.get_unchecked({} as usize{})",
            to_rvalue(&Memory::SSA(*ptr), session),
            if *offset == 0 { String::new() } else { format!(" + {offset}") },
        ),
        Memory::List { ptr, offset } => match session.data_ptrs.get(ptr) {
            Some(d) => format!(
                "*heap.data.get_unchecked_mut(dp{d}{})",
                if *offset == 0 { String::new() } else { format!(" + {offset}") },
            ),
            None => unreachable!(),
        },
    }
}

fn phi_register(pair: (SSA, SSA)) -> String {
    format!("p{:03x}{:03x}", pair.0.to_u32(), pair.1.to_u32())
}

fn alloc(size: usize) -> (String, usize) {
    // match size {
    //     0 => (String::from("heap.alloc_0()"), 0),
    //     ..=3 => (String::from("heap.alloc_3()"), 3),
    //     ..=8 => (String::from("heap.alloc_8()"), 8),
    //     ..=18 => (String::from("heap.alloc_18()"), 18),
    //     ..=38 => (String::from("heap.alloc_38()"), 38),
    //     ..=158 => (String::from("heap.alloc_158()"), 158),
    //     ..=638 => (String::from("heap.alloc_638()"), 638),
    //     ..=2558 => (String::from("heap.alloc_2558()"), 2558),
    //     _ => (format!("heap.alloc_large({size})"), size),
    // }
    match size {
        0 => (format!("heap.alloc(0)"), 0),
        ..=3 => (format!("heap.alloc(3)"), 3),
        ..=8 => (format!("heap.alloc(8)"), 8),
        ..=18 => (format!("heap.alloc(18)"), 18),
        ..=38 => (format!("heap.alloc(38)"), 38),
        ..=158 => (format!("heap.alloc(158)"), 158),
        ..=638 => (format!("heap.alloc(638)"), 638),
        ..=2558 => (format!("heap.alloc(2558)"), 2558),
        _ => (format!("heap.alloc({size})"), size),
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct BlockId(u32);

#[derive(Clone, Copy, Debug)]
enum HeapValue {
    Header { size: u32, id: Option<BlockId> },
    RefCount,
    Scalar(u32),
    FuncPointer(SpanHash),
    Ptr(BlockId),
}

impl HeapValue {
    pub fn get_header_size(&self) -> Option<u32> {
        match self {
            HeapValue::Header { size, .. } => Some(*size),
            _ => None,
        }
    }
}

fn simulate_heap(
    value: &Value,
    mut id: Option<BlockId>,
    buffer: &mut Vec<HeapValue>,
    block_id: &mut u32,
) {
    match value {
        Value::Scalar(_) => unreachable!(),
        Value::Int(n) => {
            let mut alloc_success = false;

            for block_size in [3, 8, 18, 38, 158, 638, 2558] {
                if n.nums.len() < block_size {
                    buffer.push(HeapValue::Header { size: block_size as u32, id });
                    buffer.push(HeapValue::RefCount);
                    buffer.push(HeapValue::Scalar(n.nums.len() as u32 | if n.is_neg { 0x8000_0000 } else { 0 }));

                    for i in 0..(block_size - 1) {
                        buffer.push(HeapValue::Scalar(*n.nums.get(i).unwrap_or(&0)));
                    }

                    alloc_success = true;
                    break;
                }
            }

            // wow... such a big integer...
            if !alloc_success {
                todo!()
            }
        },
        Value::List(values) | Value::Compound(values) => {
            let is_list = matches!(value, Value::List(_));
            let mut extra_data = vec![];
            let mut alloc_success = false;

            if is_list {
                buffer.push(HeapValue::Header { size: 3, id });
                buffer.push(HeapValue::RefCount);

                *block_id += 1;
                id = Some(BlockId(*block_id));
                buffer.push(HeapValue::Ptr(id.unwrap()));
                buffer.push(HeapValue::Scalar(0));
                buffer.push(HeapValue::Scalar(values.len() as u32));
            }

            let data_len = if is_list { values.len() + 1 } else { values.len() } as u32;

            for block_size in [3, 8, 18, 38, 158, 638, 2558] {
                if data_len <= block_size {
                    buffer.push(HeapValue::Header { size: block_size, id });
                    buffer.push(HeapValue::RefCount);

                    if is_list {
                        buffer.push(HeapValue::Scalar(values.len() as u32));
                    }

                    for value in values.iter() {
                        match value {
                            Value::Scalar(n) => {
                                buffer.push(HeapValue::Scalar(*n));
                            },
                            Value::Int(_) | Value::List(_) | Value::Compound(_) => {
                                *block_id += 1;
                                buffer.push(HeapValue::Ptr(BlockId(*block_id)));
                                simulate_heap(value, Some(BlockId(*block_id)), &mut extra_data, block_id);
                            },
                            Value::FuncPointer(ptr) => {
                                buffer.push(HeapValue::FuncPointer(*ptr));
                            },
                        }
                    }

                    for _ in 0..(block_size - data_len) {
                        buffer.push(HeapValue::Scalar(0));
                    }

                    alloc_success = true;
                    buffer.extend(extra_data);
                    break;
                }
            }

            if !alloc_success {
                todo!()
            }
        },
        Value::FuncPointer(_) => unreachable!(),
    }
}

// It allocates a single large block, split them into smaller blocks and write values to the small blocks.
// It makes the program more efficient by reducing the number of allocations, but we have to be careful not to make dangling blocks.
// For example, if it allocates a block of 40 scalars and only use the first 25 scalars, we have to make sure that the remaining
// 15 scalars are pushed to the freelists.
fn calc_free_blocks(simulated_heap_len: usize) -> Vec<(u32, usize)> {
    // Below algorithm should be identical to this match expression.
    //
    // return match simulated_heap_len {
    //     // heap.alloc will give exactly this size of block, so we don't have to create extra free blocks.
    //     5 | 10 | 20 | 40 | 160 | 640 | 2560 => vec![],
    //
    //     // It has allocated a block of 20 scalars, but using only the first 15 scalars.
    //     // We have to push the last 5 scalars to freelist_3.
    //     // The pointer returned by `heap.alloc` points to the first scalar of the data, not the header, so
    //     // we have to subtract 2, hence the index is 13, not 15.
    //     15 => vec![(5, 13)],
    //
    //     // Likewise, heap.alloc returned a block of 40 scalars, so we have to free the remaining 15 scalars.
    //     25 => vec![(10, 23), (5, 33)],
    //
    //     30 => vec![(10, 28)],
    //     35 => vec![(5, 33)],
    //     45 => vec![(20, 43), (10, 63), (5, 73)],
    //     50 => vec![(20, 48), (10, 68)],
    //     55 => vec![(20, 53), (5, 73)],
    //     // ... goes on and on
    // };

    let mut cursor = simulated_heap_len - 2;
    let target = match simulated_heap_len {
        ..=5 => 3,
        ..=10 => 8,
        ..=20 => 18,
        ..=40 => 38,
        ..=160 => 158,
        ..=640 => 638,
        ..=2560 => 2558,
        _ => todo!(),
    };
    let mut result = vec![];

    while cursor < target {
        let diff = (target - cursor) as u32;

        match diff {
            5 | 10 | 20 | 40 | 160 | 640 | 2560 => {
                result.push((diff, cursor));
                break;
            },
            15 => {
                result.push((10, cursor));
                cursor += 10;
            },
            25 | 30 | 35 => {
                result.push((20, cursor));
                cursor += 20;
            },
            ..160 => {
                result.push((40, cursor));
                cursor += 40;
            },
            ..640 => {
                result.push((160, cursor));
                cursor += 160;
            },
            ..2560 => {
                result.push((640, cursor));
                cursor += 640;
            },
            _ => {
                result.push((2560, cursor));
                cursor += 2560;
            },
        }
    }

    result
}

