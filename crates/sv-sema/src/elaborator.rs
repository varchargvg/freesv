use std::collections::HashMap;
use sv_parser::ast::{ModuleNode, AlwaysBlockNode, ExprNode, StmtNode, GenerateNode, GenerateElement};
use sv_sim::{RuntimeVal, LogicVal};

#[derive(Debug, Clone, PartialEq)]
pub struct ElaboratedModule {
    pub instance_name: String,
    pub module_name: String,
    pub initial_blocks: Vec<Vec<StmtNode>>,
    pub always_blocks: Vec<AlwaysBlockNode>,
    pub continuous_assigns: Vec<(ExprNode, ExprNode)>,
    pub parameters: HashMap<String, RuntimeVal>,
    pub submodules: HashMap<String, ElaboratedModule>,
}

impl ElaboratedModule {
    pub fn resolve_path(&self, path: &[&str]) -> Option<&ElaboratedModule> {
        if path.is_empty() {
            return Some(self);
        }
        let first = path[0];
        if let Some(sub) = self.submodules.get(first) {
            sub.resolve_path(&path[1..])
        } else {
            None
        }
    }
}

pub struct Elaborator {
    pub modules: HashMap<String, ModuleNode>,
}

fn get_expr_width(expr: &ExprNode, param_env: &HashMap<String, RuntimeVal>) -> Option<usize> {
    match expr {
        ExprNode::Literal(lit) => {
            if let Some(tick) = lit.find('\'') {
                let width_str = &lit[..tick];
                if let Ok(w) = width_str.parse::<usize>() {
                    return Some(w);
                }
            }
            if let Some(l) = LogicVal::parse(lit) {
                Some(l.bits.len())
            } else if lit.parse::<u64>().is_ok() {
                Some(32)
            } else {
                None
            }
        }
        ExprNode::Variable(name) => {
            if let Some(RuntimeVal::Logic(ref l)) = param_env.get(name) {
                Some(l.bits.len())
            } else {
                Some(1)
            }
        }
        ExprNode::BinaryOp { lhs, rhs, .. } => {
            let wl = get_expr_width(lhs, param_env);
            let wr = get_expr_width(rhs, param_env);
            match (wl, wr) {
                (Some(l), Some(r)) => Some(std::cmp::max(l, r)),
                (Some(w), None) | (None, Some(w)) => Some(w),
                _ => None,
            }
        }
        ExprNode::Concat(exprs) => {
            let mut total = 0;
            for e in exprs {
                total += get_expr_width(e, param_env)?;
            }
            Some(total)
        }
        ExprNode::Replication { count, concat } => {
            let count_val = crate::const_fold::fold_expression(count, param_env).ok()?;
            let count_num = match count_val {
                RuntimeVal::Logic(ref l) => l.to_u64()? as usize,
                _ => return None,
            };
            let concat_width = get_expr_width(concat, param_env)?;
            Some(concat_width * count_num)
        }
        _ => Some(1),
    }
}

impl Elaborator {
    pub fn new(module_nodes: Vec<ModuleNode>) -> Self {
        let mut modules = HashMap::new();
        for m in module_nodes {
            modules.insert(m.name.clone(), m);
        }
        Self { modules }
    }

    pub fn elaborate(&self, top_module_name: &str) -> Result<ElaboratedModule, String> {
        self.elaborate_instance(top_module_name, "top", &HashMap::new())
    }

    fn elaborate_instance(
        &self, 
        module_name: &str, 
        instance_name: &str,
        overrides: &HashMap<String, RuntimeVal>,
    ) -> Result<ElaboratedModule, String> {
        let module_def = self.modules.get(module_name)
            .ok_or_else(|| format!("Module definition '{}' not found during elaboration", module_name))?;

        // 1. Build parameter environment sequentially, taking overrides into account for non-local params
        let mut param_env = HashMap::new();
        for p in &module_def.parameters {
            let val = if !p.is_localparam && overrides.contains_key(&p.name) {
                overrides.get(&p.name).unwrap().clone()
            } else if let Some(ref def_expr) = p.default_value {
                crate::const_fold::fold_expression(def_expr, &param_env)?
            } else {
                RuntimeVal::Logic(LogicVal::from_u64(0, 32))
            };
            param_env.insert(p.name.clone(), val);
        }

        // 2. Ensure any other overrides are present
        for (name, val) in overrides {
            if !param_env.contains_key(name) {
                param_env.insert(name.clone(), val.clone());
            }
        }

        // 3. Elaborate submodules recursively, calculating their overrides
        let mut submodules = HashMap::new();
        for inst in &module_def.instances {
            let sub_def = self.modules.get(&inst.module_name)
                .ok_or_else(|| format!("Submodule definition '{}' not found", inst.module_name))?;

            // Validate port connectivity on module instantiation
            for (port_name, expr) in &inst.connections {
                let target_port = if port_name.starts_with("port_") {
                    if let Ok(idx) = port_name["port_".len()..].parse::<usize>() {
                        sub_def.ports.get(idx)
                    } else {
                        sub_def.ports.iter().find(|p| p.name == *port_name)
                    }
                } else {
                    sub_def.ports.iter().find(|p| p.name == *port_name)
                };

                let target_port = target_port.ok_or_else(|| {
                    format!("Port '{}' not found on submodule '{}'", port_name, inst.module_name)
                })?;

                // Check width compatibility
                if let Some(w) = get_expr_width(expr, &param_env) {
                    if target_port.width != w {
                        return Err(format!(
                            "Port width mismatch on connection '{}' of instance '{}' (module '{}'): expected {}, got {}",
                            target_port.name, inst.instance_name, inst.module_name, target_port.width, w
                        ));
                    }
                }
            }

            let mut sub_overrides = HashMap::new();
            for (i, (opt_name, expr)) in inst.parameter_overrides.iter().enumerate() {
                let evaluated = crate::const_fold::fold_expression(expr, &param_env)?;
                if let Some(ref name) = opt_name {
                    sub_overrides.insert(name.clone(), evaluated);
                } else {
                    if i < sub_def.parameters.len() {
                        let param_name = &sub_def.parameters[i].name;
                        sub_overrides.insert(param_name.clone(), evaluated);
                    }
                }
            }

            let sub_elaborated = self.elaborate_instance(&inst.module_name, &inst.instance_name, &sub_overrides)?;
            submodules.insert(inst.instance_name.clone(), sub_elaborated);
        }

        let mut initial_blocks = module_def.initial_blocks.clone();
        let mut always_blocks = module_def.always_blocks.clone();
        let mut continuous_assigns = module_def.continuous_assigns.clone();

        // Resolve generate blocks
        for gen in &module_def.generates {
            self.resolve_generate(gen, &mut param_env, &mut initial_blocks, &mut always_blocks, &mut continuous_assigns, &mut submodules)?;
        }

        Ok(ElaboratedModule {
            instance_name: instance_name.to_string(),
            module_name: module_name.to_string(),
            initial_blocks,
            always_blocks,
            continuous_assigns,
            parameters: param_env,
            submodules,
        })
    }

    fn resolve_generate(
        &self,
        gen: &GenerateNode,
        param_env: &mut HashMap<String, RuntimeVal>,
        initial_blocks: &mut Vec<Vec<StmtNode>>,
        always_blocks: &mut Vec<AlwaysBlockNode>,
        continuous_assigns: &mut Vec<(ExprNode, ExprNode)>,
        submodules: &mut HashMap<String, ElaboratedModule>,
    ) -> Result<(), String> {
        if let Some(ref cond) = gen.cond {
            let val = crate::const_fold::fold_expression(cond, param_env)?;
            let chosen_branch = if val.is_true() {
                &gen.then_branch
            } else if let Some(ref else_branch) = gen.else_branch {
                else_branch
            } else {
                return Ok(());
            };
            
            for elem in chosen_branch {
                self.resolve_generate_element(elem, param_env, initial_blocks, always_blocks, continuous_assigns, submodules)?;
            }
        } else if let (Some(ref var), Some(ref start_expr), Some(ref end_expr)) = (&gen.loop_var, &gen.loop_start, &gen.loop_end) {
            let start_val = crate::const_fold::fold_expression(start_expr, param_env)?;
            let end_val = crate::const_fold::fold_expression(end_expr, param_env)?;
            
            let start = match start_val {
                RuntimeVal::Logic(ref val) => val.to_u64().unwrap_or(0),
                _ => 0,
            };
            let end = match end_val {
                RuntimeVal::Logic(ref val) => val.to_u64().unwrap_or(0),
                _ => 0,
            };
            
            for i in start..end {
                param_env.insert(var.clone(), RuntimeVal::Logic(LogicVal::from_u64(i, 32)));
                for elem in &gen.then_branch {
                    self.resolve_generate_element(elem, param_env, initial_blocks, always_blocks, continuous_assigns, submodules)?;
                }
            }
            param_env.remove(var);
        }
        Ok(())
    }

    fn resolve_generate_element(
        &self,
        elem: &GenerateElement,
        param_env: &mut HashMap<String, RuntimeVal>,
        initial_blocks: &mut Vec<Vec<StmtNode>>,
        always_blocks: &mut Vec<AlwaysBlockNode>,
        continuous_assigns: &mut Vec<(ExprNode, ExprNode)>,
        submodules: &mut HashMap<String, ElaboratedModule>,
    ) -> Result<(), String> {
        match elem {
            GenerateElement::Initial(stmts) => {
                initial_blocks.push(stmts.clone());
            }
            GenerateElement::Always(block) => {
                always_blocks.push(block.clone());
            }
            GenerateElement::Assign(lhs, rhs) => {
                continuous_assigns.push((lhs.clone(), rhs.clone()));
            }
            GenerateElement::Instance(inst) => {
                let sub_def = self.modules.get(&inst.module_name)
                    .ok_or_else(|| format!("Submodule definition '{}' not found", inst.module_name))?;
                
                let mut sub_overrides = HashMap::new();
                for (i, (opt_name, expr)) in inst.parameter_overrides.iter().enumerate() {
                    let evaluated = crate::const_fold::fold_expression(expr, param_env)?;
                    if let Some(ref name) = opt_name {
                        sub_overrides.insert(name.clone(), evaluated);
                    } else {
                        if i < sub_def.parameters.len() {
                            let param_name = &sub_def.parameters[i].name;
                            sub_overrides.insert(param_name.clone(), evaluated);
                        }
                    }
                }
                
                let sub_elaborated = self.elaborate_instance(&inst.module_name, &inst.instance_name, &sub_overrides)?;
                submodules.insert(inst.instance_name.clone(), sub_elaborated);
            }
            GenerateElement::Parameter(param) => {
                let val = if let Some(ref expr) = param.default_value {
                    crate::const_fold::fold_expression(expr, param_env)?
                } else {
                    RuntimeVal::Logic(LogicVal::from_u64(0, 32))
                };
                param_env.insert(param.name.clone(), val);
            }
            GenerateElement::Generate(nested) => {
                self.resolve_generate(nested, param_env, initial_blocks, always_blocks, continuous_assigns, submodules)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sv_parser::ast::{ModuleNode, ModuleInstanceNode, ParameterNode};

    #[test]
    fn test_elaboration_hierarchy() {
        let leaf_module = ModuleNode {
            name: "Leaf".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: Vec::new(),
            parameters: Vec::new(),
            generates: Vec::new(),
        };

        let sub_module = ModuleNode {
            name: "Sub".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: vec![
                ModuleInstanceNode {
                    module_name: "Leaf".to_string(),
                    instance_name: "u_leaf".to_string(),
                    connections: Vec::new(),
                    parameter_overrides: Vec::new(),
                }
            ],
            parameters: Vec::new(),
            generates: Vec::new(),
        };

        let top_module = ModuleNode {
            name: "Top".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: vec![
                ModuleInstanceNode {
                    module_name: "Sub".to_string(),
                    instance_name: "u_sub".to_string(),
                    connections: Vec::new(),
                    parameter_overrides: Vec::new(),
                }
            ],
            parameters: Vec::new(),
            generates: Vec::new(),
        };

        let elaborator = Elaborator::new(vec![top_module, sub_module, leaf_module]);
        let root = elaborator.elaborate("Top").unwrap();

        assert_eq!(root.instance_name, "top");
        assert_eq!(root.module_name, "Top");
        assert_eq!(root.submodules.len(), 1);

        let sub = root.submodules.get("u_sub").unwrap();
        assert_eq!(sub.instance_name, "u_sub");
        assert_eq!(sub.module_name, "Sub");
        assert_eq!(sub.submodules.len(), 1);

        let leaf = sub.submodules.get("u_leaf").unwrap();
        assert_eq!(leaf.instance_name, "u_leaf");
        assert_eq!(leaf.module_name, "Leaf");

        let resolved = root.resolve_path(&["u_sub", "u_leaf"]).unwrap();
        assert_eq!(resolved.module_name, "Leaf");
    }

    #[test]
    fn test_parameter_propagation() {
        let leaf_module = ModuleNode {
            name: "Leaf".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: Vec::new(),
            parameters: vec![
                ParameterNode {
                    name: "WIDTH".to_string(),
                    default_value: Some(ExprNode::Literal("8".to_string())),
                    is_localparam: false,
                }
            ],
            generates: Vec::new(),
        };

        let top_module = ModuleNode {
            name: "Top".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: vec![
                ModuleInstanceNode {
                    module_name: "Leaf".to_string(),
                    instance_name: "u_leaf".to_string(),
                    connections: Vec::new(),
                    parameter_overrides: vec![
                        (Some("WIDTH".to_string()), ExprNode::Literal("16".to_string()))
                    ],
                }
            ],
            parameters: Vec::new(),
            generates: Vec::new(),
        };

        let elaborator = Elaborator::new(vec![top_module, leaf_module]);
        let root = elaborator.elaborate("Top").unwrap();

        let leaf = root.submodules.get("u_leaf").unwrap();
        let width_val = leaf.parameters.get("WIDTH").unwrap();
        if let RuntimeVal::Logic(ref l) = width_val {
            assert_eq!(l.to_u64().unwrap(), 16);
        } else {
            panic!("Expected LogicVal parameter");
        }
    }

    #[test]
    fn test_localparam_propagation_scoping() {
        let sub_module = ModuleNode {
            name: "SubParam".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: Vec::new(),
            parameters: vec![
                ParameterNode {
                    name: "WIDTH".to_string(),
                    default_value: Some(ExprNode::Literal("8".to_string())),
                    is_localparam: false,
                },
                ParameterNode {
                    name: "DOUBLE_WIDTH".to_string(),
                    default_value: Some(ExprNode::BinaryOp {
                        op: "*".to_string(),
                        lhs: Box::new(ExprNode::Variable("WIDTH".to_string())),
                        rhs: Box::new(ExprNode::Literal("2".to_string())),
                    }),
                    is_localparam: true,
                }
            ],
            generates: Vec::new(),
        };

        let top_module = ModuleNode {
            name: "TopParam".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: vec![
                ModuleInstanceNode {
                    module_name: "SubParam".to_string(),
                    instance_name: "u_sub".to_string(),
                    connections: Vec::new(),
                    parameter_overrides: vec![
                        (Some("WIDTH".to_string()), ExprNode::Literal("10".to_string()))
                    ],
                }
            ],
            parameters: Vec::new(),
            generates: Vec::new(),
        };

        let elaborator = Elaborator::new(vec![top_module, sub_module]);
        let root = elaborator.elaborate("TopParam").unwrap();

        let sub = root.submodules.get("u_sub").unwrap();
        let width_val = sub.parameters.get("WIDTH").unwrap();
        if let RuntimeVal::Logic(ref l) = width_val {
            assert_eq!(l.to_u64().unwrap(), 10);
        } else {
            panic!("Expected LogicVal parameter WIDTH");
        }

        let double_width_val = sub.parameters.get("DOUBLE_WIDTH").unwrap();
        if let RuntimeVal::Logic(ref l) = double_width_val {
            assert_eq!(l.to_u64().unwrap(), 20);
        } else {
            panic!("Expected LogicVal localparam DOUBLE_WIDTH");
        }
    }

    #[test]
    fn test_port_connectivity_validation() {
        use sv_parser::ast::PortNode;

        let sub_module = ModuleNode {
            name: "Sub".to_string(),
            ports: vec![
                PortNode { name: "clk".to_string(), width: 1 },
                PortNode { name: "data".to_string(), width: 8 },
            ],
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: Vec::new(),
            parameters: Vec::new(),
            generates: Vec::new(),
        };

        let top_valid_named = ModuleNode {
            name: "TopValid".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: vec![
                ModuleInstanceNode {
                    module_name: "Sub".to_string(),
                    instance_name: "u_sub".to_string(),
                    connections: vec![
                        ("clk".to_string(), ExprNode::Literal("1'b0".to_string())),
                        ("data".to_string(), ExprNode::Literal("8'hff".to_string())),
                    ],
                    parameter_overrides: Vec::new(),
                }
            ],
            parameters: Vec::new(),
            generates: Vec::new(),
        };

        let elab_valid = Elaborator::new(vec![top_valid_named, sub_module.clone()]);
        assert!(elab_valid.elaborate("TopValid").is_ok());

        let top_invalid_port = ModuleNode {
            name: "TopInvalidPort".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: vec![
                ModuleInstanceNode {
                    module_name: "Sub".to_string(),
                    instance_name: "u_sub".to_string(),
                    connections: vec![
                        ("non_existent".to_string(), ExprNode::Literal("1'b0".to_string())),
                    ],
                    parameter_overrides: Vec::new(),
                }
            ],
            parameters: Vec::new(),
            generates: Vec::new(),
        };

        let elab_invalid_port = Elaborator::new(vec![top_invalid_port, sub_module.clone()]);
        assert!(elab_invalid_port.elaborate("TopInvalidPort").is_err());

        let top_width_mismatch = ModuleNode {
            name: "TopWidthMismatch".to_string(),
            ports: Vec::new(),
            initial_blocks: Vec::new(),
            always_blocks: Vec::new(),
            continuous_assigns: Vec::new(),
            instances: vec![
                ModuleInstanceNode {
                    module_name: "Sub".to_string(),
                    instance_name: "u_sub".to_string(),
                    connections: vec![
                        ("clk".to_string(), ExprNode::Literal("8'hff".to_string())),
                    ],
                    parameter_overrides: Vec::new(),
                }
            ],
            parameters: Vec::new(),
            generates: Vec::new(),
        };

        let elab_width_mismatch = Elaborator::new(vec![top_width_mismatch, sub_module.clone()]);
        assert!(elab_width_mismatch.elaborate("TopWidthMismatch").is_err());
    }
}
