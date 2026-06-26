use std::path::Path;
use std::collections::HashMap;
use sv_preprocessor::{SourceManager, Preprocessor};
use sv_lexer::Lexer;
use sv_parser::Parser;
use sv_sema::{SymbolTable, Elaborator, ElaboratedModule};

fn main() {
    println!("Initializing FreeSV Compiler...");
    
    let mut src_mgr = SourceManager::new();
    let test_path = Path::new("tests/uvm_verification_test.sv");

    if !test_path.exists() {
        println!("Error: Please create a test file at tests/uvm_verification_test.sv");
        return;
    }

    // 1. Preprocessing
    let mut preprocessor = Preprocessor::new(&mut src_mgr);
    if let Some(parent) = test_path.parent() {
        preprocessor.add_include_dir(parent);
    }
    match preprocessor.preprocess_file(test_path) {
        Ok(preprocessed_source) => {
            println!("Successfully preprocessed: {:?}\n", test_path);
            
            // 2. Lexing & Parsing
            let lexer = Lexer::new(&preprocessed_source);
            let mut parser = Parser::new(lexer);
            let ast_nodes = parser.parse_file();
            let mut classes = Vec::new();
            let mut modules = Vec::new();
            let mut interfaces = Vec::new();
            let mut covergroups = Vec::new();
            let mut enum_constants = Vec::new();
            let mut dpi_imports = Vec::new();
            for node in ast_nodes {
                match node {
                    sv_parser::ast::ASTNode::Class(c) => classes.push(c),
                    sv_parser::ast::ASTNode::Module(m) => modules.push(m),
                    sv_parser::ast::ASTNode::Interface(i) => interfaces.push(i),
                    sv_parser::ast::ASTNode::Covergroup(cg) => covergroups.push(cg),
                    sv_parser::ast::ASTNode::EnumConstant(name, val) => enum_constants.push((name, val)),
                    sv_parser::ast::ASTNode::DpiImport { name, return_type, arguments } => {
                        dpi_imports.push((name, return_type, arguments));
                    }
                }
            }

            // Resolve package imports for classes
            let mut class_names = std::collections::HashSet::new();
            for c in &classes {
                class_names.insert(c.name.clone());
            }

            for class in &mut classes {
                if let Some(ref p) = class.parent_class {
                    if !p.contains("::") {
                        for imp in &parser.imports {
                            let resolved = format!("{}::{}", imp, p);
                            if class_names.contains(&resolved) {
                                class.parent_class = Some(resolved);
                                break;
                            }
                        }
                    }
                }
                for var in &mut class.variables {
                    if !var.data_type.contains("::") {
                        for imp in &parser.imports {
                            let resolved = format!("{}::{}", imp, var.data_type);
                            if class_names.contains(&resolved) {
                                var.data_type = resolved;
                                break;
                            }
                        }
                    }
                }
                for method in &mut class.methods {
                    if !method.return_type.contains("::") {
                        for imp in &parser.imports {
                            let resolved = format!("{}::{}", imp, method.return_type);
                            if class_names.contains(&resolved) {
                                method.return_type = resolved;
                                break;
                            }
                        }
                    }
                }
            }
            
            if classes.is_empty() && modules.is_empty() {
                println!("No valid class or module block found in the file.");
                return;
            }

            // 2. Build Semantic structures and Register Classes in VM
            let mut sym_table = SymbolTable::new();
            let mut parent_map: HashMap<String, String> = HashMap::new();
            use sv_sim::{VM, Compiler, LogicVal, RuntimeVal};
            let mut vm = VM::new();

            // Register DPI imports
            for (name, return_type, arguments) in dpi_imports {
                vm.register_dpi_import(name, return_type, arguments);
            }

            // Register enum constants in VM globals
            for (name, val) in enum_constants {
                vm.globals.insert(name, RuntimeVal::Logic(LogicVal::from_u64(val, 32)));
            }
            
            // Register covergroups
            for cg in &covergroups {
                vm.register_covergroup(cg.clone());
                vm.register_class(&cg.name, None, Vec::new(), HashMap::new(), Vec::new(), false);
            }
            
            // Register Interfaces as VM Classes (enabling Virtual Interfaces)
            for intf in &interfaces {
                for var in &intf.variables {
                    sym_table.define_variable(&intf.name, var.name.clone(), var.data_type.clone());
                }
                
                let mut intf_variables = intf.variables.clone();
                for cb in &intf.clocking_blocks {
                    let cb_class_name = format!("{}::{}", intf.name, cb.name);
                    let mut cb_vars = Vec::new();
                    for item in &cb.items {
                        cb_vars.push(sv_parser::ast::VariableNode {
                            name: item.name.clone(),
                            data_type: "logic".to_string(),
                            is_rand: false,
                            array_size: None,
                            is_associative: false,
                        });
                    }
                    vm.register_class(&cb_class_name, None, cb_vars, HashMap::new(), Vec::new(), false);
                    
                    intf_variables.push(sv_parser::ast::VariableNode {
                        name: cb.name.clone(),
                        data_type: cb_class_name,
                        is_rand: false,
                        array_size: None,
                        is_associative: false,
                    });
                }
                
                for mp in &intf.modports {
                    let mp_class_name = format!("{}::{}", intf.name, mp.name);
                    let mut mp_vars = Vec::new();
                    for port in &mp.ports {
                        mp_vars.push(sv_parser::ast::VariableNode {
                            name: port.name.clone(),
                            data_type: "logic".to_string(),
                            is_rand: false,
                            array_size: None,
                            is_associative: false,
                        });
                    }
                    vm.register_class(&mp_class_name, None, mp_vars, HashMap::new(), Vec::new(), false);
                }

                vm.register_class(&intf.name, None, intf_variables, HashMap::new(), Vec::new(), false);
            }
            
            for class in &classes {
                if let Some(parent) = &class.parent_class {
                    parent_map.insert(class.name.clone(), parent.clone());
                }

                // Populate variables in semantic checker
                for var in &class.variables {
                    sym_table.define_variable(&class.name, var.name.clone(), var.data_type.clone());
                }

                // Register class in VM
                let mut var_types = HashMap::new();
                let mut curr_class = class.name.clone();
                loop {
                    if let Some(syms) = sym_table.table.get(&curr_class) {
                        for (name, sym) in syms {
                            var_types.insert(name.clone(), sym.data_type.clone());
                        }
                    }
                    if let Some(parent) = parent_map.get(&curr_class) {
                        curr_class = parent.clone();
                    } else {
                        break;
                    }
                }

                let mut methods_code = HashMap::new();
                for method in &class.methods {
                    let mut insts = Compiler::compile_method(method, &var_types);
                    rewrite_instruction_types(&mut insts, &class_names, &parser.imports);
                    println!("Class '{}' method '{}' bytecode:", class.name, method.method_name);
                    for (pc, inst) in insts.iter().enumerate() {
                        println!("  {:2}: {:?}", pc, inst);
                    }
                    methods_code.insert(method.method_name.clone(), insts);
                }
                vm.register_class_complete(
                    &class.name,
                    class.parent_class.clone(),
                    class.implements_classes.clone(),
                    class.is_interface_class,
                    class.variables.clone(),
                    methods_code,
                    class.constraints.clone(),
                    class.is_struct,
                    class.is_union,
                );
            }

            // 3. Verification: Test Inheritance Lookup
            println!("\n--- SEMANTIC INHERITANCE VERIFICATION ---");
            let target_class = "MyUvmDriver";
            let target_var = "packet_id";
            
            if let Some(sym) = sym_table.lookup_with_inheritance(target_class, target_var, &parent_map) {
                println!("SUCCESS: Found '{}' in '{}' (Inheritance resolution active)", sym.name, target_class);
            } else {
                println!("ERROR: Could not resolve '{}' in '{}'", target_var, target_class);
            }

            // 4. Verification: Simulation Engine (End-to-End Compile & Run)
            println!("\n--- SIMULATION RUNTIME VERIFICATION ---");
            
            let top_module_name = if modules.iter().any(|m| m.name == "top") {
                "top".to_string()
            } else if !modules.is_empty() {
                modules[0].name.clone()
            } else {
                "".to_string()
            };

            if !top_module_name.is_empty() {
                println!("Elaborating top module '{}'...", top_module_name);
                let elaborator = Elaborator::new(modules);
                match elaborator.elaborate(&top_module_name) {
                    Ok(elaborated_top) => {
                        compile_elaborated_module(&elaborated_top, &mut vm, &class_names, &parser.imports);
                    }
                    Err(e) => {
                        println!("Elaboration failed: {}", e);
                    }
                }
                println!("\nRunning simulation...");
                vm.run();
            } else if let Some(class) = classes.iter().find(|c| c.name == "MyUvmDriver") {
                if let Some(method) = class.methods.iter().find(|m| m.method_name == "build_phase") {
                    println!("Compiling method '{}' from class '{}'...", method.method_name, class.name);
                    let mut var_types = HashMap::new();
                    let mut curr_class = class.name.clone();
                    loop {
                        if let Some(syms) = sym_table.table.get(&curr_class) {
                            for (name, sym) in syms {
                                var_types.insert(name.clone(), sym.data_type.clone());
                            }
                        }
                        if let Some(parent) = parent_map.get(&curr_class) {
                            curr_class = parent.clone();
                        } else {
                            break;
                        }
                    }
                    let mut program = Compiler::compile_method(method, &var_types);
                    rewrite_instruction_types(&mut program, &class_names, &parser.imports);
                    
                    println!("Generated Bytecode:");
                    for (pc, inst) in program.iter().enumerate() {
                        println!("  {:2}: {:?}", pc, inst);
                    }
                    println!("");

                    vm.register_process(program);
                    
                    println!("Running simulation...");
                    vm.run();
                } else {
                    println!("ERROR: build_phase method not found.");
                }
            } else {
                println!("ERROR: MyUvmDriver class not found.");
            }
        }
        Err(e) => println!("Failed to load test file: {}", e),
    }
}

fn rewrite_instruction_types(
    insts: &mut [sv_sim::Instruction],
    class_names: &std::collections::HashSet<String>,
    imports: &[String],
) {
    for inst in insts {
        match inst {
            sv_sim::Instruction::NewObject(ref mut name) => {
                if !name.contains("::") {
                    for imp in imports {
                        let resolved = format!("{}::{}", imp, name);
                        if class_names.contains(&resolved) {
                            *name = resolved;
                            break;
                        }
                    }
                }
            }
            sv_sim::Instruction::CallStaticMethod { ref mut class_name, .. } => {
                if !class_name.contains("::") {
                    for imp in imports {
                        let resolved = format!("{}::{}", imp, class_name);
                        if class_names.contains(&resolved) {
                            *class_name = resolved;
                            break;
                        }
                    }
                }
            }
            sv_sim::Instruction::Cast { ref mut dest_type, .. } => {
                if !dest_type.contains("::") {
                    for imp in imports {
                        let resolved = format!("{}::{}", imp, dest_type);
                        if class_names.contains(&resolved) {
                            *dest_type = resolved;
                            break;
                        }
                    }
                }
            }
            sv_sim::Instruction::RegisterAssign { ref mut rhs_expr, .. } => {
                rewrite_instruction_types(rhs_expr, class_names, imports);
            }
            sv_sim::Instruction::AssertProperty {
                ref mut success_insts,
                ref mut fail_insts,
                ..
            } => {
                if let Some(ref mut succ) = success_insts {
                    rewrite_instruction_types(succ, class_names, imports);
                }
                if let Some(ref mut fail) = fail_insts {
                    rewrite_instruction_types(fail, class_names, imports);
                }
            }
            _ => {}
        }
    }
}

fn compile_elaborated_module(
    module: &ElaboratedModule,
    vm: &mut sv_sim::VM,
    class_names: &std::collections::HashSet<String>,
    imports: &[String],
) {
    println!("Compiling elaborated module '{}' (instance '{}')", module.module_name, module.instance_name);
    
    // Compile initial blocks
    for (i, initial_block) in module.initial_blocks.iter().enumerate() {
        let dummy_method = sv_parser::ast::MethodNode {
            return_type: "void".to_string(),
            method_name: format!("{}_initial_block_{}", module.instance_name, i),
            arguments: Vec::new(),
            body: initial_block.clone(),
        };
        
        let mut program = sv_sim::Compiler::compile_method(&dummy_method, &HashMap::new());
        rewrite_instruction_types(&mut program, class_names, imports);
        println!("  Initial Block {} Bytecode:", i);
        for (pc, inst) in program.iter().enumerate() {
            println!("    {:2}: {:?}", pc, inst);
        }
        vm.register_process(program);
    }

    // Compile always blocks
    for (i, always_block) in module.always_blocks.iter().enumerate() {
        let mut body_insts = Vec::new();
        sv_sim::Compiler::compile_statement(&always_block.body, &mut body_insts, &HashMap::new());
        rewrite_instruction_types(&mut body_insts, class_names, imports);
        println!("  Always Block {} (kind '{}') Bytecode:", i, always_block.kind);
        for (pc, inst) in body_insts.iter().enumerate() {
            println!("    {:2}: {:?}", pc, inst);
        }
        if always_block.kind == "always_comb" {
            vm.register_always_comb(body_insts);
        } else if always_block.kind == "always_ff" {
            if let Some(ref ev) = always_block.event_control {
                vm.register_always_ff(ev, body_insts);
            } else {
                vm.register_always_comb(body_insts);
            }
        } else {
            vm.register_always_comb(body_insts);
        }
    }

    // Compile continuous assignments
    for (i, (lhs, rhs)) in module.continuous_assigns.iter().enumerate() {
        if let sv_parser::ast::ExprNode::Variable(ref name) = lhs {
            let mut rhs_expr = Vec::new();
            sv_sim::Compiler::compile_expression(rhs, &mut rhs_expr);
            rewrite_instruction_types(&mut rhs_expr, class_names, imports);
            println!("  Continuous Assignment {} (assign {} = RHS) Bytecode:", i, name);
            for (pc, inst) in rhs_expr.iter().enumerate() {
                println!("    {:2}: {:?}", pc, inst);
            }
            vm.register_continuous_assign(name.clone(), rhs_expr);
        }
    }

    // Recursively compile submodules
    for submodule in module.submodules.values() {
        compile_elaborated_module(submodule, vm, class_names, imports);
    }
}
