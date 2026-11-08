use std::collections::HashMap;
use sv_parser::ast::{ASTNode, ClassNode, ModuleNode, StmtNode, ExprNode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Logic { width: usize },
    Int,
    Byte,
    Real,
    String,
    Class(String),
    Array { element: Box<Type>, size: Option<usize> },
    Void,
    Unknown,
}

impl Type {
    pub fn is_compatible(&self, other: &Type) -> bool {
        match (self, other) {
            (Type::Logic { .. }, Type::Logic { .. }) => true,
            (Type::Int, Type::Int) | (Type::Int, Type::Logic { .. }) | (Type::Logic { .. }, Type::Int) => true,
            (Type::Byte, Type::Int) | (Type::Int, Type::Byte) | (Type::Byte, Type::Byte) => true,
            (Type::Real, Type::Real) => true,
            (Type::String, Type::String) => true,
            (Type::Class(a), Type::Class(b)) => a == b,
            (Type::Array { element: e1, size: s1 }, Type::Array { element: e2, size: s2 }) => {
                e1 == e2 && s1 == s2
            }
            (Type::Void, Type::Void) => true,
            _ => false,
        }
    }

    pub fn from_str(type_name: &str, array_size: Option<usize>) -> Self {
        let base_type = match type_name {
            "int" | "integer" => Type::Int,
            "byte" => Type::Byte,
            "real" => Type::Real,
            "string" => Type::String,
            "void" => Type::Void,
            "logic" | "reg" | "wire" => Type::Logic { width: 1 },
            other => {
                if other.starts_with("logic") {
                    if let Some(start) = other.find('[') {
                        if let Some(colon) = other.find(':') {
                            if let Some(end) = other.find(']') {
                                let msb_str = other[start + 1..colon].trim();
                                let lsb_str = other[colon + 1..end].trim();
                                if let (Ok(msb), Ok(lsb)) = (msb_str.parse::<isize>(), lsb_str.parse::<isize>()) {
                                    let width = (msb - lsb).abs() as usize + 1;
                                    return Type::Logic { width };
                                }
                            }
                        }
                    }
                    Type::Logic { width: 1 }
                } else {
                    Type::Class(other.to_string())
                }
            }
        };

        if let Some(size) = array_size {
            Type::Array {
                element: Box::new(base_type),
                size: Some(size),
            }
        } else {
            base_type
        }
    }
}

pub struct TypeChecker {
    pub class_variables: HashMap<String, HashMap<String, Type>>,
    pub class_parents: HashMap<String, String>,
    pub class_methods: HashMap<String, HashMap<String, (Type, Vec<Type>)>>,
    pub class_implements: HashMap<String, Vec<String>>,
    pub modport_directions: HashMap<String, HashMap<String, String>>,
    pub clocking_directions: HashMap<String, HashMap<String, String>>,
}

impl TypeChecker {
    pub fn new(nodes: &[ASTNode]) -> Self {
        let mut class_variables = HashMap::new();
        let mut class_parents = HashMap::new();
        let mut class_methods = HashMap::new();
        let mut class_implements = HashMap::new();
        let mut modport_directions = HashMap::new();
        let mut clocking_directions = HashMap::new();

        for node in nodes {
            if let ASTNode::Class(c) = node {
                class_parents.insert(c.name.clone(), c.parent_class.clone().unwrap_or_default());
                class_implements.insert(c.name.clone(), c.implements_classes.clone());
                
                let mut vars = HashMap::new();
                for v in &c.variables {
                    vars.insert(v.name.clone(), Type::from_str(&v.data_type, v.array_size));
                }
                class_variables.insert(c.name.clone(), vars);

                let mut methods = HashMap::new();
                for m in &c.methods {
                    let ret_ty = Type::from_str(&m.return_type, None);
                    let arg_tys = vec![Type::Int; m.arguments.len()];
                    methods.insert(m.method_name.clone(), (ret_ty, arg_tys));
                }
                class_methods.insert(c.name.clone(), methods);
            } else if let ASTNode::Interface(i) = node {
                let mut intf_vars = HashMap::new();
                for v in &i.variables {
                    intf_vars.insert(v.name.clone(), Type::from_str(&v.data_type, v.array_size));
                }
                
                for cb in &i.clocking_blocks {
                    let cb_class_name = format!("{}::{}", i.name, cb.name);
                    intf_vars.insert(cb.name.clone(), Type::Class(cb_class_name.clone()));
                    
                    let mut cb_vars = HashMap::new();
                    let mut directions = HashMap::new();
                    for item in &cb.items {
                        let ty = intf_vars.get(&item.name).cloned().unwrap_or(Type::Logic { width: 32 });
                        cb_vars.insert(item.name.clone(), ty);
                        directions.insert(item.name.clone(), item.dir.clone());
                    }
                    class_variables.insert(cb_class_name.clone(), cb_vars);
                    clocking_directions.insert(cb_class_name, directions);
                }
                
                class_variables.insert(i.name.clone(), intf_vars);

                for mp in &i.modports {
                    let mp_class_name = format!("{}::{}", i.name, mp.name);
                    let mut mp_vars = HashMap::new();
                    let mut directions = HashMap::new();
                    for port in &mp.ports {
                        let ty = class_variables.get(&i.name)
                            .and_then(|vars| vars.get(&port.name))
                            .cloned()
                            .unwrap_or(Type::Logic { width: 32 });
                        mp_vars.insert(port.name.clone(), ty);
                        directions.insert(port.name.clone(), port.dir.clone());
                    }
                    class_variables.insert(mp_class_name.clone(), mp_vars);
                    modport_directions.insert(mp_class_name, directions);
                }
            }
        }

        Self {
            class_variables,
            class_parents,
            class_methods,
            class_implements,
            modport_directions,
            clocking_directions,
        }
    }

    pub fn lookup_modport_direction(&self, class_name: &str, var_name: &str) -> Option<String> {
        self.modport_directions.get(class_name).and_then(|vars| vars.get(var_name).cloned())
    }
    
    pub fn lookup_clocking_direction(&self, class_name: &str, var_name: &str) -> Option<String> {
        self.clocking_directions.get(class_name).and_then(|vars| vars.get(var_name).cloned())
    }

    pub fn lookup_class_variable(&self, class_name: &str, var_name: &str) -> Option<Type> {
        if let Some(vars) = self.class_variables.get(class_name) {
            if let Some(ty) = vars.get(var_name) {
                return Some(ty.clone());
            }
        }
        if let Some(parent) = self.class_parents.get(class_name) {
            if !parent.is_empty() {
                return self.lookup_class_variable(parent, var_name);
            }
        }
        None
    }

    pub fn lookup_class_method(&self, class_name: &str, method_name: &str) -> Option<(Type, Vec<Type>)> {
        if let Some(methods) = self.class_methods.get(class_name) {
            if let Some(sig) = methods.get(method_name) {
                return Some(sig.clone());
            }
        }
        if let Some(parent) = self.class_parents.get(class_name) {
            if !parent.is_empty() {
                return self.lookup_class_method(parent, method_name);
            }
        }
        None
    }

    pub fn check_class(&self, class_node: &ClassNode) -> Result<(), String> {
        // If it's a concrete class, check that it implements all methods from its implemented interface classes
        if !class_node.is_interface_class {
            let mut required_methods = std::collections::HashSet::new();
            for imp in &class_node.implements_classes {
                self.gather_interface_methods(imp, &mut required_methods);
            }
            
            // Subtract methods implemented by this class or inherited from parent classes
            let mut available_methods = std::collections::HashSet::new();
            for m in &class_node.methods {
                available_methods.insert(m.method_name.clone());
            }
            
            // Traverse parent class hierarchy to gather inherited methods
            let mut curr_parent = class_node.parent_class.clone();
            while let Some(parent_name) = curr_parent {
                if parent_name.is_empty() {
                    break;
                }
                if let Some(methods) = self.class_methods.get(&parent_name) {
                    for m_name in methods.keys() {
                        available_methods.insert(m_name.clone());
                    }
                }
                curr_parent = self.class_parents.get(&parent_name).cloned();
            }
            
            for req in required_methods {
                if !available_methods.contains(&req) {
                    return Err(format!(
                        "Class '{}' does not implement required interface method '{}'",
                        class_node.name, req
                    ));
                }
            }
        }

        for method in &class_node.methods {
            let mut env = HashMap::new();
            for arg in &method.arguments {
                env.insert(arg.clone(), Type::Int);
            }
            for stmt in &method.body {
                self.check_stmt(stmt, &mut env, Some(&class_node.name))?;
            }
        }
        Ok(())
    }

    fn gather_interface_methods(&self, interface_name: &str, methods: &mut std::collections::HashSet<String>) {
        if let Some(methods_map) = self.class_methods.get(interface_name) {
            for m_name in methods_map.keys() {
                methods.insert(m_name.clone());
            }
        }
        if let Some(extended) = self.class_implements.get(interface_name) {
            for ext in extended {
                self.gather_interface_methods(ext, methods);
            }
        }
        if let Some(parent) = self.class_parents.get(interface_name) {
            if !parent.is_empty() {
                self.gather_interface_methods(parent, methods);
            }
        }
    }

    pub fn check_module(&self, module_node: &ModuleNode) -> Result<(), String> {
        let mut env = HashMap::new();
        for p in &module_node.parameters {
            env.insert(p.name.clone(), Type::Int);
        }

        for initial in &module_node.initial_blocks {
            for stmt in initial {
                self.check_stmt(stmt, &mut env, None)?;
            }
        }
        for always in &module_node.always_blocks {
            self.check_stmt(&always.body, &mut env, None)?;
        }
        for (lhs, rhs) in &module_node.continuous_assigns {
            let lhs_ty = self.infer_expr(lhs, &env, None)?;
            let rhs_ty = self.infer_expr(rhs, &env, None)?;
            if lhs_ty != Type::Unknown && rhs_ty != Type::Unknown && !lhs_ty.is_compatible(&rhs_ty) {
                return Err(format!("Type mismatch in continuous assignment: cannot assign {:?} to {:?}", rhs_ty, lhs_ty));
            }
        }
        Ok(())
    }

    pub fn check_stmt(&self, stmt: &StmtNode, env: &mut HashMap<String, Type>, current_class: Option<&str>) -> Result<(), String> {
        match stmt {
            StmtNode::Assign { lhs, rhs } | StmtNode::NonBlockingAssign { lhs, rhs } => {
                let lhs_ty = self.infer_expr(lhs, env, current_class)?;
                let rhs_ty = self.infer_expr(rhs, env, current_class)?;
                
                // Enforce direction checks (modport / clocking block input)
                if let ExprNode::MemberSelect { receiver, field } = lhs {
                    let rec_ty = self.infer_expr(receiver, env, current_class)?;
                    if let Type::Class(ref class_name) = rec_ty {
                        if let Some(dir) = self.lookup_modport_direction(class_name, field) {
                            if dir == "input" {
                                return Err(format!("Cannot write to input modport variable '{}' of '{}'", field, class_name));
                            }
                        }
                        if let Some(dir) = self.lookup_clocking_direction(class_name, field) {
                            if dir == "input" {
                                return Err(format!("Cannot write to input clocking block variable '{}' of '{}'", field, class_name));
                            }
                        }
                    }
                }

                if lhs_ty != Type::Unknown && rhs_ty != Type::Unknown && !lhs_ty.is_compatible(&rhs_ty) {
                    return Err(format!("Type mismatch in assignment: cannot assign {:?} to {:?}", rhs_ty, lhs_ty));
                }
            }
            StmtNode::If { cond, then_branch, else_branch } => {
                self.infer_expr(cond, env, current_class)?;
                self.check_stmt(then_branch, env, current_class)?;
                if let Some(eb) = else_branch {
                    self.check_stmt(eb, env, current_class)?;
                }
            }
            StmtNode::For { init, cond, step, body } => {
                self.check_stmt(init, env, current_class)?;
                self.infer_expr(cond, env, current_class)?;
                self.check_stmt(step, env, current_class)?;
                self.check_stmt(body, env, current_class)?;
            }
            StmtNode::While { cond, body } => {
                self.infer_expr(cond, env, current_class)?;
                self.check_stmt(body, env, current_class)?;
            }
            StmtNode::Repeat { count, body } => {
                self.infer_expr(count, env, current_class)?;
                self.check_stmt(body, env, current_class)?;
            }
            StmtNode::Forever(body) => {
                self.check_stmt(body, env, current_class)?;
            }
            StmtNode::BeginEnd(stmts) | StmtNode::Fork(stmts) => {
                for s in stmts {
                    self.check_stmt(s, env, current_class)?;
                }
            }
            StmtNode::Assert { cond, success_block, fail_block } => {
                self.infer_expr(cond, env, current_class)?;
                if let Some(sb) = success_block {
                    self.check_stmt(sb, env, current_class)?;
                }
                if let Some(fb) = fail_block {
                    self.check_stmt(fb, env, current_class)?;
                }
            }
            StmtNode::Display { args, .. } => {
                for arg in args {
                    self.infer_expr(arg, env, current_class)?;
                }
            }
            StmtNode::Call { instance, method_name, args, .. } => {
                if instance.is_none() {
                    if let Some(cls) = current_class {
                        if let Some((_ret_ty, _arg_tys)) = self.lookup_class_method(cls, method_name) {
                            if args.len() != _arg_tys.len() {
                                return Err(format!("Method {} expects {} arguments, got {}", method_name, _arg_tys.len(), args.len()));
                            }
                        }
                    }
                }
                for arg in args {
                    self.infer_expr(arg, env, current_class)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn infer_expr(&self, expr: &ExprNode, env: &HashMap<String, Type>, current_class: Option<&str>) -> Result<Type, String> {
        match expr {
            ExprNode::Literal(lit) => {
                if sv_sim::LogicVal::parse(lit).is_some() {
                    Ok(Type::Logic { width: 32 })
                } else if lit.parse::<u64>().is_ok() {
                    Ok(Type::Int)
                } else {
                    Ok(Type::String)
                }
            }
            ExprNode::Variable(name) => {
                if name == "this" || name == "super" {
                    if let Some(cls) = current_class {
                        return Ok(Type::Class(cls.to_string()));
                    }
                }
                if let Some(ty) = env.get(name) {
                    return Ok(ty.clone());
                }
                if let Some(cls) = current_class {
                    if let Some(ty) = self.lookup_class_variable(cls, name) {
                        return Ok(ty);
                    }
                }
                if current_class.is_some() {
                    Err(format!("Undeclared identifier '{}'", name))
                } else {
                    Ok(Type::Unknown)
                }
            }
            ExprNode::BinaryOp { op: _, lhs, rhs } => {
                let l_ty = self.infer_expr(lhs, env, current_class)?;
                let r_ty = self.infer_expr(rhs, env, current_class)?;
                if l_ty == Type::Unknown || r_ty == Type::Unknown {
                    return Ok(Type::Unknown);
                }
                match (l_ty, r_ty) {
                    (Type::Logic { width: w1 }, Type::Logic { width: w2 }) => {
                        Ok(Type::Logic { width: std::cmp::max(w1, w2) })
                    }
                    (Type::Int, Type::Int) | (Type::Int, Type::Logic { .. }) | (Type::Logic { .. }, Type::Int) => {
                        Ok(Type::Int)
                    }
                    _ => Ok(Type::Unknown),
                }
            }
            ExprNode::UnaryOp { expr, .. } => {
                self.infer_expr(expr, env, current_class)
            }
            ExprNode::MemberSelect { receiver, field } => {
                let rec_ty = self.infer_expr(receiver, env, current_class)?;
                if let Type::Class(ref class_name) = rec_ty {
                    if let Some(ty) = self.lookup_class_variable(class_name, field) {
                        Ok(ty)
                    } else {
                        Err(format!("Field '{}' not found in class '{}'", field, class_name))
                    }
                } else {
                    Ok(Type::Unknown)
                }
            }
            ExprNode::ArrayIndex { array, index } => {
                self.infer_expr(index, env, current_class)?;
                let arr_ty = self.infer_expr(array, env, current_class)?;
                match arr_ty {
                    Type::Array { element, .. } => Ok(*element),
                    _ => Ok(Type::Unknown),
                }
            }
            ExprNode::Call { instance, method_name, args } => {
                if let Some(ref inst) = instance {
                    let inst_ty = self.infer_expr(inst, env, current_class)?;
                    if let Type::Class(ref class_name) = inst_ty {
                        if let Some((ret_ty, _)) = self.lookup_class_method(class_name, method_name) {
                            return Ok(ret_ty);
                        }
                    }
                } else if let Some(cls) = current_class {
                    if let Some((ret_ty, _)) = self.lookup_class_method(cls, method_name) {
                        return Ok(ret_ty);
                    }
                }
                for arg in args {
                    self.infer_expr(arg, env, current_class)?;
                }
                Ok(Type::Unknown)
            }
            ExprNode::New(..) => {
                Ok(Type::Unknown)
            }
            _ => Ok(Type::Unknown),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_type_compatibility() {
        let t_int = Type::Int;
        let t_logic32 = Type::Logic { width: 32 };
        let t_logic8 = Type::Logic { width: 8 };
        let t_string = Type::String;

        assert!(t_int.is_compatible(&t_logic32));
        assert!(t_logic32.is_compatible(&t_int));
        assert!(t_logic8.is_compatible(&t_logic32));
        assert!(!t_int.is_compatible(&t_string));

        let arr_int_dyn = Type::Array {
            element: Box::new(Type::Int),
            size: None,
        };
        let arr_int_dyn2 = Type::Array {
            element: Box::new(Type::Int),
            size: None,
        };
        let arr_logic_dyn = Type::Array {
            element: Box::new(Type::Logic { width: 32 }),
            size: None,
        };

        assert!(arr_int_dyn.is_compatible(&arr_int_dyn2));
        assert!(!arr_int_dyn.is_compatible(&arr_logic_dyn));
    }

    #[test]
    fn test_type_checker_class() {
        use sv_parser::ast::{ClassNode, VariableNode, MethodNode, StmtNode, ExprNode, ASTNode};
        
        let class_node = ClassNode {
            name: "MyClass".to_string(),
            parent_class: None,
            parent_class_parameters: None,
            implements_classes: Vec::new(),
            implements_classes_parameters: Vec::new(),
            is_interface_class: false,
            variables: vec![
                VariableNode {
                    name: "x".to_string(),
                    data_type: "int".to_string(),
                    is_rand: false,
                    array_size: None,
                    is_associative: false,
                }
            ],
            methods: vec![
                MethodNode {
                    return_type: "void".to_string(),
                    method_name: "set_x".to_string(),
                    arguments: Vec::new(),
                    body: vec![
                        StmtNode::Assign {
                            lhs: ExprNode::Variable("x".to_string()),
                            rhs: ExprNode::Literal("5".to_string()),
                        },
                    ],
                }
            ],
            constraints: Vec::new(),
            is_struct: false,
            is_union: false,
            is_packed: false,
            parameters: Vec::new(),
            nested_classes: Vec::new(),
        };

        let nodes = vec![ASTNode::Class(class_node.clone())];
        let checker = TypeChecker::new(&nodes);
        assert!(checker.check_class(&class_node).is_ok());

        let bad_class_node = ClassNode {
            name: "MyClass".to_string(),
            parent_class: None,
            parent_class_parameters: None,
            implements_classes: Vec::new(),
            implements_classes_parameters: Vec::new(),
            is_interface_class: false,
            variables: vec![
                VariableNode {
                    name: "x".to_string(),
                    data_type: "int".to_string(),
                    is_rand: false,
                    array_size: None,
                    is_associative: false,
                }
            ],
            methods: vec![
                MethodNode {
                    return_type: "void".to_string(),
                    method_name: "set_x".to_string(),
                    arguments: Vec::new(),
                    body: vec![
                        StmtNode::Assign {
                            lhs: ExprNode::Variable("y".to_string()),
                            rhs: ExprNode::Literal("5".to_string()),
                        },
                    ],
                }
            ],
            constraints: Vec::new(),
            is_struct: false,
            is_union: false,
            is_packed: false,
            parameters: Vec::new(),
            nested_classes: Vec::new(),
        };
        let bad_nodes = vec![ASTNode::Class(bad_class_node.clone())];
        let bad_checker = TypeChecker::new(&bad_nodes);
        assert!(bad_checker.check_class(&bad_class_node).is_err());
    }

    #[test]
    fn test_interface_class_method_compliance() {
        use sv_parser::ast::{ClassNode, MethodNode, ASTNode};

        // Define interface class IntfA with method "foo"
        let mut intf_a = ClassNode::new("IntfA");
        intf_a.is_interface_class = true;
        intf_a.methods.push(MethodNode {
            return_type: "void".to_string(),
            method_name: "foo".to_string(),
            arguments: Vec::new(),
            body: Vec::new(),
        });

        // Define class ConcreteB implementing IntfA but NOT implementing "foo"
        let mut concrete_b = ClassNode::new("ConcreteB");
        concrete_b.implements_classes.push("IntfA".to_string());

        let nodes_fail = vec![ASTNode::Class(intf_a.clone()), ASTNode::Class(concrete_b.clone())];
        let checker_fail = TypeChecker::new(&nodes_fail);
        assert!(checker_fail.check_class(&concrete_b).is_err());

        // Now define class ConcreteC implementing IntfA and implementing "foo"
        let mut concrete_c = ClassNode::new("ConcreteC");
        concrete_c.implements_classes.push("IntfA".to_string());
        concrete_c.methods.push(MethodNode {
            return_type: "void".to_string(),
            method_name: "foo".to_string(),
            arguments: Vec::new(),
            body: Vec::new(),
        });

        let nodes_pass = vec![ASTNode::Class(intf_a), ASTNode::Class(concrete_c.clone())];
        let checker_pass = TypeChecker::new(&nodes_pass);
        assert!(checker_pass.check_class(&concrete_c).is_ok());
    }
}
