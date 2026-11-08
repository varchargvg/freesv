use std::collections::HashMap;
use sv_parser::ast::{ExprNode, StmtNode, MethodNode};
use crate::runtime::Instruction;
use crate::value::LogicVal;

pub struct Compiler;

impl Compiler {
    pub fn compile_method(method: &MethodNode, var_types: &HashMap<String, String>) -> Vec<Instruction> {
        let mut insts = Vec::new();
        for arg in method.arguments.iter().rev() {
            insts.push(Instruction::StoreVar(arg.clone()));
        }
        for stmt in &method.body {
            Self::compile_statement(stmt, &mut insts, var_types);
        }
        insts.push(Instruction::Halt);
        insts
    }

    pub fn compile_statement(stmt: &StmtNode, insts: &mut Vec<Instruction>, var_types: &HashMap<String, String>) {
        match stmt {
            StmtNode::Delay(amt) => {
                insts.push(Instruction::Delay(*amt));
            }
            StmtNode::ClockDelay(amt) => {
                insts.push(Instruction::ClockDelay(*amt));
            }
            StmtNode::Display { fmt, args } => {
                for arg in args {
                    Self::compile_expression_with_types(arg, insts, var_types);
                }
                insts.push(Instruction::Display(fmt.clone()));
            }
            StmtNode::Assign { lhs, rhs } => {
                match rhs {
                    ExprNode::New(ref args) => {
                        let mut class_name = String::new();
                        if let ExprNode::Variable(name) = lhs {
                            if let Some(t) = var_types.get(name) {
                                class_name = t.clone();
                            }
                        }
                        if class_name.is_empty() {
                            class_name = "Object".to_string(); // fallback
                        }
                        if class_name == "mailbox" {
                            if !args.is_empty() {
                                Self::compile_expression_with_types(&args[0], insts, var_types);
                                insts.push(Instruction::NewMailbox { bound_specified: true });
                            } else {
                                insts.push(Instruction::NewMailbox { bound_specified: false });
                            }
                        } else if class_name == "semaphore" {
                            if !args.is_empty() {
                                Self::compile_expression_with_types(&args[0], insts, var_types);
                                insts.push(Instruction::NewSemaphore { keys_specified: true });
                            } else {
                                insts.push(Instruction::NewSemaphore { keys_specified: false });
                            }
                        } else {
                            insts.push(Instruction::NewObject(class_name));
                        }
                        match lhs {
                            ExprNode::Variable(name) => {
                                insts.push(Instruction::StoreVar(name.clone()));
                            }
                            ExprNode::MemberSelect { receiver, field } => {
                                Self::compile_expression_with_types(receiver, insts, var_types);
                                insts.push(Instruction::StoreField(field.clone()));
                            }
                            ExprNode::ArrayIndex { array, index } => {
                                Self::compile_expression_with_types(array, insts, var_types);
                                Self::compile_expression_with_types(index, insts, var_types);
                                insts.push(Instruction::StoreElement);
                            }
                            _ => {}
                        }
                    }
                    _ => {
                        Self::compile_expression_with_types(rhs, insts, var_types);
                        match lhs {
                            ExprNode::Variable(name) => {
                                insts.push(Instruction::StoreVar(name.clone()));
                            }
                            ExprNode::MemberSelect { receiver, field } => {
                                Self::compile_expression_with_types(receiver, insts, var_types);
                                insts.push(Instruction::StoreField(field.clone()));
                            }
                            ExprNode::ArrayIndex { array, index } => {
                                Self::compile_expression_with_types(array, insts, var_types);
                                Self::compile_expression_with_types(index, insts, var_types);
                                insts.push(Instruction::StoreElement);
                            }
                            _ => {}
                        }
                    }
                }
            }
            StmtNode::NonBlockingAssign { lhs, rhs } => {
                // Non-blocking assignments: evaluate RHS, then emit NBA store.
                // The VM will queue these into nba_updates and apply them during
                // the NBA region of the current time slot.
                Self::compile_expression_with_types(rhs, insts, var_types);
                match lhs {
                    ExprNode::Variable(name) => {
                        insts.push(Instruction::StoreVarNonBlocking(name.clone()));
                    }
                    ExprNode::MemberSelect { receiver, field } => {
                        Self::compile_expression_with_types(receiver, insts, var_types);
                        insts.push(Instruction::StoreFieldNonBlocking(field.clone()));
                    }
                    ExprNode::ArrayIndex { array, index } => {
                        Self::compile_expression_with_types(array, insts, var_types);
                        Self::compile_expression_with_types(index, insts, var_types);
                        insts.push(Instruction::StoreElementNonBlocking);
                    }
                    _ => {}
                }
            }
            StmtNode::Fork(threads) => {
                let jump_idx = insts.len();
                insts.push(Instruction::Halt);
                
                let mut target_pcs = Vec::new();
                for thread in threads {
                    let target_pc = insts.len();
                    target_pcs.push(target_pc);
                    
                    Self::compile_statement(thread, insts, var_types);
                    insts.push(Instruction::Halt);
                }
                
                let after_join_pc = insts.len();
                insts[jump_idx] = Instruction::Jump(after_join_pc);
                
                insts.push(Instruction::Fork(target_pcs));
                insts.push(Instruction::Join);
            }
            StmtNode::BeginEnd(stmts) => {
                for s in stmts {
                    Self::compile_statement(s, insts, var_types);
                }
            }
            StmtNode::Call { instance, method_name, args, is_static } => {
                if method_name == "run_test" {
                    if let Some(arg) = args.first() {
                        Self::compile_expression_with_types(arg, insts, var_types);
                    }
                    insts.push(Instruction::RunTest);
                } else if method_name == "$cast" && args.len() >= 2 {
                    if let ExprNode::Variable(ref dest_name) = args[0] {
                        let dest_type = var_types.get(dest_name).cloned().unwrap_or_default();
                        Self::compile_expression_with_types(&args[1], insts, var_types);
                        insts.push(Instruction::Cast {
                            dest_name: dest_name.clone(),
                            dest_type,
                        });
                    }
                } else if method_name == "$dumpfile" {
                    if let Some(arg) = args.first() {
                        Self::compile_expression_with_types(arg, insts, var_types);
                    }
                    insts.push(Instruction::DumpFile);
                } else if method_name == "$dumpvars" {
                    insts.push(Instruction::DumpVars);
                } else {
                    let is_mailbox_get_peek = if let Some(ref inst_name) = instance {
                        if let Some(t) = var_types.get(inst_name) {
                            t == "mailbox" && (method_name == "get" || method_name == "peek" || method_name == "try_get" || method_name == "try_peek")
                        } else {
                            false
                        }
                    } else {
                        false
                    };

                    for (i, arg) in args.iter().enumerate() {
                        if is_mailbox_get_peek && i == 0 {
                            if let ExprNode::Variable(ref var_name) = arg {
                                insts.push(Instruction::PushString(var_name.clone()));
                            } else {
                                Self::compile_expression_with_types(arg, insts, var_types);
                            }
                        } else {
                            Self::compile_expression_with_types(arg, insts, var_types);
                        }
                    }
                    if method_name == "randomize" {
                        if let Some(inst_name) = instance {
                            insts.push(Instruction::LoadVar(inst_name.clone()));
                        } else {
                            insts.push(Instruction::LoadVar("this".to_string()));
                        }
                        insts.push(Instruction::Randomize { inline_constraints: Vec::new() });
                    } else if *is_static {
                        let class_name = instance.clone().unwrap_or_default();
                        insts.push(Instruction::CallStaticMethod {
                            class_name,
                            method_name: method_name.clone(),
                            num_args: args.len(),
                        });
                    } else if instance.as_deref() == Some("super") {
                        insts.push(Instruction::LoadVar("super".to_string()));
                        insts.push(Instruction::CallSuperMethod {
                            method_name: method_name.clone(),
                            num_args: args.len(),
                        });
                    } else {
                        if let Some(inst_name) = instance {
                            insts.push(Instruction::LoadVar(inst_name.clone()));
                        } else {
                            if var_types.contains_key("this") {
                                insts.push(Instruction::LoadVar("this".to_string()));
                            } else {
                                insts.push(Instruction::PushNull);
                            }
                        }
                        insts.push(Instruction::CallMethod {
                            method_name: method_name.clone(),
                            num_args: args.len(),
                        });
                    }
                }
            }
            StmtNode::Randomize { instance, inline_constraints } => {
                if let Some(inst_name) = instance {
                    insts.push(Instruction::LoadVar(inst_name.clone()));
                } else {
                    insts.push(Instruction::LoadVar("this".to_string()));
                }
                insts.push(Instruction::Randomize { inline_constraints: inline_constraints.clone() });
            }
            StmtNode::ConstraintMode { instance, constraint_name, enable } => {
                Self::compile_expression_with_types(instance, insts, var_types);
                let target_specified = constraint_name.is_some();
                if let Some(ref c_name) = constraint_name {
                    insts.push(Instruction::PushString(c_name.clone()));
                }
                Self::compile_expression_with_types(enable, insts, var_types);
                insts.push(Instruction::ConstraintMode { target_specified });
            }
            StmtNode::RandMode { instance, variable_name, enable } => {
                Self::compile_expression_with_types(instance, insts, var_types);
                let target_specified = variable_name.is_some();
                if let Some(ref v_name) = variable_name {
                    insts.push(Instruction::PushString(v_name.clone()));
                }
                Self::compile_expression_with_types(enable, insts, var_types);
                insts.push(Instruction::RandMode { target_specified });
            }
            StmtNode::Assert { cond, success_block, fail_block } => {
                Self::compile_expression_with_types(cond, insts, var_types);
                let branch_idx = insts.len();
                insts.push(Instruction::Halt); // BranchIfFalse placeholder
                
                if let Some(success) = success_block {
                    Self::compile_statement(success, insts, var_types);
                }
                
                let jump_idx = insts.len();
                insts.push(Instruction::Halt); // Jump placeholder
                
                let else_start_pc = insts.len();
                insts[branch_idx] = Instruction::BranchIfFalse(else_start_pc);
                
                if let Some(fail) = fail_block {
                    Self::compile_statement(fail, insts, var_types);
                } else {
                    insts.push(Instruction::Display("Assertion Failed!".to_string()));
                }
                
                let end_pc = insts.len();
                insts[jump_idx] = Instruction::Jump(end_pc);
            }
            StmtNode::If { cond, then_branch, else_branch } => {
                Self::compile_expression_with_types(cond, insts, var_types);
                let branch_idx = insts.len();
                insts.push(Instruction::Halt);
                
                Self::compile_statement(then_branch, insts, var_types);
                
                if let Some(else_stmt) = else_branch {
                    let jump_idx = insts.len();
                    insts.push(Instruction::Halt);
                    
                    let else_start_pc = insts.len();
                    insts[branch_idx] = Instruction::BranchIfFalse(else_start_pc);
                    
                    Self::compile_statement(else_stmt, insts, var_types);
                    
                    let end_pc = insts.len();
                    insts[jump_idx] = Instruction::Jump(end_pc);
                } else {
                    let end_pc = insts.len();
                    insts[branch_idx] = Instruction::BranchIfFalse(end_pc);
                }
            }
            StmtNode::For { init, cond, step, body } => {
                Self::compile_statement(init, insts, var_types);
                let start_pc = insts.len();
                
                Self::compile_expression_with_types(cond, insts, var_types);
                let branch_idx = insts.len();
                insts.push(Instruction::Halt);
                
                Self::compile_statement(body, insts, var_types);
                Self::compile_statement(step, insts, var_types);
                
                insts.push(Instruction::Jump(start_pc));
                
                let end_pc = insts.len();
                insts[branch_idx] = Instruction::BranchIfFalse(end_pc);
            }
            StmtNode::While { cond, body } => {
                let start_pc = insts.len();
                Self::compile_expression_with_types(cond, insts, var_types);
                let branch_idx = insts.len();
                insts.push(Instruction::Halt);
                
                Self::compile_statement(body, insts, var_types);
                insts.push(Instruction::Jump(start_pc));
                
                let end_pc = insts.len();
                insts[branch_idx] = Instruction::BranchIfFalse(end_pc);
            }
            StmtNode::Forever(body) => {
                let start_pc = insts.len();
                Self::compile_statement(body, insts, var_types);
                insts.push(Instruction::Jump(start_pc));
            }
            StmtNode::Repeat { count, body } => {
                let tmp_name = format!("__tmp_repeat_{}", insts.len());
                Self::compile_expression_with_types(count, insts, var_types);
                insts.push(Instruction::StoreVar(tmp_name.clone()));
                
                let start_pc = insts.len();
                insts.push(Instruction::LoadVar(tmp_name.clone()));
                insts.push(Instruction::PushLogic(LogicVal::from_u64(0, 32)));
                insts.push(Instruction::GreaterThan);
                
                let branch_idx = insts.len();
                insts.push(Instruction::Halt);
                
                Self::compile_statement(body, insts, var_types);
                
                insts.push(Instruction::LoadVar(tmp_name.clone()));
                insts.push(Instruction::PushLogic(LogicVal::from_u64(1, 32)));
                insts.push(Instruction::Sub);
                insts.push(Instruction::StoreVar(tmp_name.clone()));
                
                insts.push(Instruction::Jump(start_pc));
                
                let end_pc = insts.len();
                insts[branch_idx] = Instruction::BranchIfFalse(end_pc);
            }
            StmtNode::Case { expr, items, default } => {
                let tmp_name = format!("__tmp_case_{}", insts.len());
                Self::compile_expression_with_types(expr, insts, var_types);
                insts.push(Instruction::StoreVar(tmp_name.clone()));
                
                let mut end_jps = Vec::new();
                for (conds, body_stmt) in items {
                    let mut body_jps = Vec::new();
                    for cond in conds {
                        insts.push(Instruction::LoadVar(tmp_name.clone()));
                        Self::compile_expression_with_types(cond, insts, var_types);
                        insts.push(Instruction::Equal);
                        let bp = insts.len();
                        insts.push(Instruction::Halt);
                        body_jps.push(bp);
                    }
                    
                    let next_item_idx = insts.len();
                    insts.push(Instruction::Halt);
                    
                    let body_start = insts.len();
                    for bp in body_jps {
                        insts[bp] = Instruction::BranchIfTrue(body_start);
                    }
                    
                    Self::compile_statement(body_stmt, insts, var_types);
                    let ep = insts.len();
                    insts.push(Instruction::Halt);
                    end_jps.push(ep);
                    
                    let next_item_start = insts.len();
                    insts[next_item_idx] = Instruction::Jump(next_item_start);
                }
                
                if let Some(default_stmt) = default {
                    Self::compile_statement(default_stmt, insts, var_types);
                }
                
                let end_case_pc = insts.len();
                for ep in end_jps {
                    insts[ep] = Instruction::Jump(end_case_pc);
                }
            }
            StmtNode::Empty => {}
            StmtNode::Trigger(name) => {
                insts.push(Instruction::TriggerEvent(name.clone()));
            }
            StmtNode::WaitEvent(name) => {
                insts.push(Instruction::WaitEvent(name.clone()));
            }
            StmtNode::ConcurrentAssert { clock, cond, success_block, fail_block } => {
                let success_insts = success_block.as_ref().map(|b| {
                    let mut insts = Vec::new();
                    Self::compile_statement(b, &mut insts, var_types);
                    insts
                });

                let fail_insts = fail_block.as_ref().map(|b| {
                    let mut insts = Vec::new();
                    Self::compile_statement(b, &mut insts, var_types);
                    insts
                });

                insts.push(Instruction::AssertProperty {
                    clock: clock.clone(),
                    cond_expr: cond.clone(),
                    success_insts,
                    fail_insts,
                });
            }
        }
    }

    pub fn compile_expression(expr: &ExprNode, insts: &mut Vec<Instruction>) {
        Self::compile_expression_with_types(expr, insts, &HashMap::new());
    }

    pub fn compile_expression_with_types(expr: &ExprNode, insts: &mut Vec<Instruction>, var_types: &HashMap<String, String>) {
        match expr {
            ExprNode::Literal(lit) => {
                if let Some(val) = LogicVal::parse(lit) {
                    insts.push(Instruction::PushLogic(val));
                } else if let Ok(num) = lit.parse::<u64>() {
                    insts.push(Instruction::PushLogic(LogicVal::from_u64(num, 32)));
                } else {
                    insts.push(Instruction::PushString(lit.clone()));
                }
            }
            ExprNode::Variable(var) => {
                insts.push(Instruction::LoadVar(var.clone()));
            }
            ExprNode::MemberSelect { receiver, field } => {
                Self::compile_expression_with_types(receiver, insts, var_types);
                insts.push(Instruction::LoadField(field.clone()));
            }
            ExprNode::Call { instance, method_name, args } => {
                if method_name == "constraint_mode" || method_name == "rand_mode" {
                    let is_constraint = method_name == "constraint_mode";
                    let mut target_specified = false;
                    let mut base_expr = None;
                    let mut field_name = String::new();

                    if let Some(ref inst_expr) = instance {
                        if let ExprNode::MemberSelect { receiver, field } = &**inst_expr {
                            target_specified = true;
                            base_expr = Some(&**receiver);
                            field_name = field.clone();
                        } else {
                            base_expr = Some(&**inst_expr);
                        }
                    }

                    if let Some(base) = base_expr {
                        Self::compile_expression_with_types(base, insts, var_types);
                    } else {
                        insts.push(Instruction::LoadVar("this".to_string()));
                    }

                    if target_specified {
                        insts.push(Instruction::PushString(field_name));
                    }

                    if !args.is_empty() {
                        Self::compile_expression_with_types(&args[0], insts, var_types);
                    } else {
                        insts.push(Instruction::PushLogic(LogicVal::from_u64(1, 32))); // default to 1 (enable)
                    }

                    if is_constraint {
                        insts.push(Instruction::ConstraintMode { target_specified });
                    } else {
                        insts.push(Instruction::RandMode { target_specified });
                    }
                    return;
                }

                if method_name == "$cast" && args.len() >= 2 {
                    if let ExprNode::Variable(ref dest_name) = args[0] {
                        let dest_type = var_types.get(dest_name).cloned().unwrap_or_default();
                        Self::compile_expression_with_types(&args[1], insts, var_types);
                        insts.push(Instruction::Cast {
                            dest_name: dest_name.clone(),
                            dest_type,
                        });
                        return;
                    }
                }

                let mut is_static = false;
                let mut class_name = String::new();
                let m_name = method_name.clone();
                
                if let Some(ref inst_expr) = instance {
                    match &**inst_expr {
                        ExprNode::ScopeSelect { .. } => {
                            is_static = true;
                            class_name = get_scope_name(inst_expr);
                        }
                        ExprNode::Variable(ref name) => {
                            if name != "this" && name != "super" && !var_types.contains_key(name) {
                                is_static = true;
                                class_name = name.clone();
                            }
                        }
                        _ => {}
                    }
                }
                
                let is_mailbox_get_peek = if let Some(ref inst_expr) = instance {
                    if let ExprNode::Variable(ref inst_name) = &**inst_expr {
                        if let Some(t) = var_types.get(inst_name) {
                            t == "mailbox" && (method_name == "get" || method_name == "peek" || method_name == "try_get" || method_name == "try_peek")
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                };

                for (i, arg) in args.iter().enumerate() {
                    if is_mailbox_get_peek && i == 0 {
                        if let ExprNode::Variable(ref var_name) = arg {
                            insts.push(Instruction::PushString(var_name.clone()));
                        } else {
                            Self::compile_expression_with_types(arg, insts, var_types);
                        }
                    } else {
                        Self::compile_expression_with_types(arg, insts, var_types);
                    }
                }
                
                let mut is_super = false;
                if let Some(ref inst_expr) = instance {
                    if let ExprNode::Variable(ref name) = &**inst_expr {
                        if name == "super" {
                            is_super = true;
                        }
                    }
                }

                if m_name == "randomize" {
                    if let Some(inst_node) = instance {
                        Self::compile_expression_with_types(inst_node, insts, var_types);
                    } else {
                        insts.push(Instruction::LoadVar("this".to_string()));
                    }
                    insts.push(Instruction::Randomize { inline_constraints: Vec::new() });
                } else if is_static {
                    insts.push(Instruction::CallStaticMethod {
                        class_name,
                        method_name: m_name,
                        num_args: args.len(),
                    });
                } else if is_super {
                    insts.push(Instruction::LoadVar("super".to_string()));
                    insts.push(Instruction::CallSuperMethod {
                        method_name: m_name,
                        num_args: args.len(),
                    });
                } else {
                    if let Some(inst_node) = instance {
                        Self::compile_expression_with_types(inst_node, insts, var_types);
                    } else {
                        if var_types.contains_key("this") {
                            insts.push(Instruction::LoadVar("this".to_string()));
                        } else {
                            insts.push(Instruction::PushNull);
                        }
                    }
                    insts.push(Instruction::CallMethod {
                        method_name: m_name,
                        num_args: args.len(),
                    });
                }
            }
            ExprNode::Randomize { instance, inline_constraints } => {
                if let Some(inst_node) = instance {
                    Self::compile_expression_with_types(inst_node, insts, var_types);
                } else {
                    insts.push(Instruction::LoadVar("this".to_string()));
                }
                insts.push(Instruction::Randomize { inline_constraints: inline_constraints.clone() });
            }
            ExprNode::ScopeSelect { .. } => {
                insts.push(Instruction::PushNull);
            }
            ExprNode::ArrayIndex { array, index } => {
                if let ExprNode::New(..) = &**array {
                    Self::compile_expression_with_types(index, insts, var_types);
                    insts.push(Instruction::NewArray);
                } else {
                    Self::compile_expression_with_types(array, insts, var_types);
                    Self::compile_expression_with_types(index, insts, var_types);
                    insts.push(Instruction::LoadElement);
                }
            }
            ExprNode::UnaryOp { op, expr } => {
                Self::compile_expression_with_types(expr, insts, var_types);
                match op.as_str() {
                    "!" => insts.push(Instruction::LogicalNot),
                    "~" => insts.push(Instruction::Not),
                    "-" => insts.push(Instruction::Neg),
                    _ => {}
                }
            }
            ExprNode::New(..) => {}
            ExprNode::BinaryOp { op, lhs, rhs } => {
                Self::compile_expression_with_types(lhs, insts, var_types);
                Self::compile_expression_with_types(rhs, insts, var_types);
                match op.as_str() {
                    "+" => insts.push(Instruction::Add),
                    "-" => insts.push(Instruction::Sub),
                    "*" => insts.push(Instruction::Mul),
                    "/" => insts.push(Instruction::Div),
                    "%" => insts.push(Instruction::Mod),
                    "&" => insts.push(Instruction::And),
                    "|" => insts.push(Instruction::Or),
                    "^" => insts.push(Instruction::Xor),
                    "==" => insts.push(Instruction::Equal),
                    "!=" => insts.push(Instruction::NotEqual),
                    "<" => insts.push(Instruction::LessThan),
                    "<=" => insts.push(Instruction::LessThanOrEqual),
                    ">" => insts.push(Instruction::GreaterThan),
                    ">=" => insts.push(Instruction::GreaterThanOrEqual),
                    "&&" => insts.push(Instruction::LogicalAnd),
                    "||" => insts.push(Instruction::LogicalOr),
                    "<<" => insts.push(Instruction::Shl),
                    ">>" => insts.push(Instruction::Shr),
                    _ => {}
                }
            }
            ExprNode::Concat(exprs) => {
                for expr in exprs {
                    Self::compile_expression_with_types(expr, insts, var_types);
                }
            }
            ExprNode::Replication { count, concat } => {
                Self::compile_expression_with_types(count, insts, var_types);
                Self::compile_expression_with_types(concat, insts, var_types);
            }
        }
    }
}

fn get_scope_name(expr: &sv_parser::ast::ExprNode) -> String {
    match expr {
        sv_parser::ast::ExprNode::Variable(name) => name.clone(),
        sv_parser::ast::ExprNode::ScopeSelect { receiver, member } => {
            format!("{}::{}", get_scope_name(receiver), member)
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sv_parser::ast::{MethodNode, StmtNode, ExprNode};

    #[test]
    fn test_compile_statements() {
        let method = MethodNode {
            return_type: "void".to_string(),
            method_name: "test".to_string(),
            arguments: Vec::new(),
            body: vec![
                StmtNode::Display {
                    fmt: "Sum is %d".to_string(),
                    args: vec![
                        ExprNode::BinaryOp {
                            op: "+".to_string(),
                            lhs: Box::new(ExprNode::Variable("a".to_string())),
                            rhs: Box::new(ExprNode::Literal("5".to_string())),
                        }
                    ]
                }
            ]
        };

        let insts = Compiler::compile_method(&method, &HashMap::new());
        
        assert_eq!(insts.len(), 5);
        
        match &insts[0] {
            Instruction::LoadVar(var) => assert_eq!(var, "a"),
            _ => panic!("Expected LoadVar"),
        }
        
        match &insts[2] {
            Instruction::Add => {}
            _ => panic!("Expected Add"),
        }

        match &insts[3] {
            Instruction::Display(fmt) => assert_eq!(fmt, "Sum is %d"),
            _ => panic!("Expected Display"),
        }
        
        match &insts[4] {
            Instruction::Halt => {}
            _ => panic!("Expected Halt"),
        }
    }

    #[test]
    fn test_compile_if_else() {
        let method = MethodNode {
            return_type: "void".to_string(),
            method_name: "test_if".to_string(),
            arguments: Vec::new(),
            body: vec![
                StmtNode::If {
                    cond: ExprNode::BinaryOp {
                        op: "==".to_string(),
                        lhs: Box::new(ExprNode::Variable("a".to_string())),
                        rhs: Box::new(ExprNode::Literal("5".to_string())),
                    },
                    then_branch: Box::new(StmtNode::Assign {
                        lhs: ExprNode::Variable("b".to_string()),
                        rhs: ExprNode::Literal("1".to_string()),
                    }),
                    else_branch: Some(Box::new(StmtNode::Assign {
                        lhs: ExprNode::Variable("b".to_string()),
                        rhs: ExprNode::Literal("0".to_string()),
                    })),
                }
            ]
        };

        let insts = Compiler::compile_method(&method, &HashMap::new());

        assert_eq!(insts.len(), 10);

        match &insts[2] {
            Instruction::Equal => {}
            _ => panic!("Expected Equal"),
        }

        match &insts[3] {
            Instruction::BranchIfFalse(target) => assert_eq!(*target, 7),
            _ => panic!("Expected BranchIfFalse"),
        }

        match &insts[6] {
            Instruction::Jump(target) => assert_eq!(*target, 9),
            _ => panic!("Expected Jump"),
        }
    }

    #[test]
    fn test_compile_for_loop() {
        let method = MethodNode {
            return_type: "void".to_string(),
            method_name: "test_for".to_string(),
            arguments: Vec::new(),
            body: vec![
                StmtNode::For {
                    init: Box::new(StmtNode::Assign {
                        lhs: ExprNode::Variable("i".to_string()),
                        rhs: ExprNode::Literal("0".to_string()),
                    }),
                    cond: ExprNode::BinaryOp {
                        op: "<".to_string(),
                        lhs: Box::new(ExprNode::Variable("i".to_string())),
                        rhs: Box::new(ExprNode::Literal("5".to_string())),
                    },
                    step: Box::new(StmtNode::Assign {
                        lhs: ExprNode::Variable("i".to_string()),
                        rhs: ExprNode::BinaryOp {
                            op: "+".to_string(),
                            lhs: Box::new(ExprNode::Variable("i".to_string())),
                            rhs: Box::new(ExprNode::Literal("1".to_string())),
                        },
                    }),
                    body: Box::new(StmtNode::Display {
                        fmt: "i = %d".to_string(),
                        args: vec![ExprNode::Variable("i".to_string())],
                    }),
                }
            ]
        };

        let insts = Compiler::compile_method(&method, &HashMap::new());

        assert_eq!(insts.len(), 14);

        match &insts[4] {
            Instruction::LessThan => {}
            _ => panic!("Expected LessThan"),
        }

        match &insts[5] {
            Instruction::BranchIfFalse(target) => assert_eq!(*target, 13),
            _ => panic!("Expected BranchIfFalse"),
        }

        match &insts[12] {
            Instruction::Jump(target) => assert_eq!(*target, 2),
            _ => panic!("Expected Jump"),
        }
    }

    #[test]
    fn test_compile_case_statement() {
        let method = MethodNode {
            return_type: "void".to_string(),
            method_name: "test_case".to_string(),
            arguments: Vec::new(),
            body: vec![
                StmtNode::Case {
                    expr: ExprNode::Variable("state".to_string()),
                    items: vec![
                        (
                            vec![ExprNode::Literal("1".to_string()), ExprNode::Literal("2".to_string())],
                            StmtNode::Assign {
                                lhs: ExprNode::Variable("val".to_string()),
                                rhs: ExprNode::Literal("10".to_string()),
                            }
                        )
                    ],
                    default: Some(Box::new(StmtNode::Assign {
                        lhs: ExprNode::Variable("val".to_string()),
                        rhs: ExprNode::Literal("20".to_string()),
                    })),
                }
            ]
        };

        let insts = Compiler::compile_method(&method, &HashMap::new());
        assert!(insts.iter().any(|i| matches!(i, Instruction::Equal)));
    }
}
