use std::collections::HashMap;
use sv_parser::ast::ExprNode;
use sv_sim::{RuntimeVal, LogicVal};

pub fn fold_expression(expr: &ExprNode, env: &HashMap<String, RuntimeVal>) -> Result<RuntimeVal, String> {
    match expr {
        ExprNode::Literal(lit) => {
            if let Some(parsed) = LogicVal::parse(lit) {
                Ok(RuntimeVal::Logic(parsed))
            } else if let Ok(val) = lit.parse::<u64>() {
                Ok(RuntimeVal::Logic(LogicVal::from_u64(val, 32)))
            } else {
                Ok(RuntimeVal::String(lit.clone()))
            }
        }
        ExprNode::Variable(name) => {
            if let Some(val) = env.get(name) {
                Ok(val.clone())
            } else {
                Err(format!("Reference to unresolved identifier '{}' in constant expression", name))
            }
        }
        ExprNode::BinaryOp { op, lhs, rhs } => {
            let left = fold_expression(lhs, env)?;
            let right = fold_expression(rhs, env)?;
            eval_binary_op(op, &left, &right)
        }
        ExprNode::UnaryOp { op, expr } => {
            let val = fold_expression(expr, env)?;
            eval_unary_op(op, &val)
        }
        ExprNode::Call { instance, method_name, args } => {
            if instance.is_none() && method_name == "$clog2" {
                if args.len() != 1 {
                    return Err("$clog2 expects exactly 1 argument".to_string());
                }
                let arg_val = fold_expression(&args[0], env)?;
                match arg_val {
                    RuntimeVal::Logic(l) => {
                        let v = l.to_u64().ok_or_else(|| "Undefined logic value in $clog2".to_string())?;
                        let res = if v <= 1 {
                            0
                        } else {
                            64 - (v - 1).leading_zeros() as u64
                        };
                        Ok(RuntimeVal::Logic(LogicVal::from_u64(res, 32)))
                    }
                    _ => Err("Invalid argument type for $clog2".to_string()),
                }
            } else {
                Err("Function call not supported in constant folding".to_string())
            }
        }
        ExprNode::Concat(exprs) => {
            let mut combined_bits = Vec::new();
            for expr in exprs {
                let val = fold_expression(expr, env)?;
                match val {
                    RuntimeVal::Logic(logic) => {
                        combined_bits.extend(logic.bits);
                    }
                    _ => return Err("Concatenation expects logic values".to_string()),
                }
            }
            Ok(RuntimeVal::Logic(LogicVal { bits: combined_bits }))
        }
        ExprNode::Replication { count, concat } => {
            let count_val = fold_expression(count, env)?;
            let count_num = match count_val {
                RuntimeVal::Logic(ref l) => {
                    l.to_u64().ok_or_else(|| "Undefined logic value for replication count".to_string())? as usize
                }
                _ => return Err("Replication count must be a numeric value".to_string()),
            };
            let concat_val = fold_expression(concat, env)?;
            match concat_val {
                RuntimeVal::Logic(ref l) => {
                    let mut repeated_bits = Vec::with_capacity(l.bits.len() * count_num);
                    for _ in 0..count_num {
                        repeated_bits.extend(l.bits.clone());
                    }
                    Ok(RuntimeVal::Logic(LogicVal { bits: repeated_bits }))
                }
                _ => Err("Replication target must fold to a logic value".to_string()),
            }
        }
        _ => Err("Unsupported expression type in constant folding".to_string()),
    }
}

fn eval_binary_op(op: &str, left: &RuntimeVal, right: &RuntimeVal) -> Result<RuntimeVal, String> {
    match (left, right) {
        (RuntimeVal::Logic(l1), RuntimeVal::Logic(l2)) => {
            let v1 = l1.to_u64().ok_or_else(|| "Undefined logic value in constant fold".to_string())?;
            let v2 = l2.to_u64().ok_or_else(|| "Undefined logic value in constant fold".to_string())?;
            let res_val = match op {
                "+" => v1.wrapping_add(v2),
                "-" => v1.wrapping_sub(v2),
                "*" => v1.wrapping_mul(v2),
                "/" => {
                    if v2 == 0 { return Err("Division by zero in constant expression".to_string()); }
                    v1 / v2
                }
                "%" => {
                    if v2 == 0 { return Err("Modulo by zero in constant expression".to_string()); }
                    v1 % v2
                }
                "<<" => v1 << v2,
                ">>" => v1 >> v2,
                "==" => if v1 == v2 { 1 } else { 0 },
                "!=" => if v1 != v2 { 1 } else { 0 },
                "<" => if v1 < v2 { 1 } else { 0 },
                "<=" => if v1 <= v2 { 1 } else { 0 },
                ">" => if v1 > v2 { 1 } else { 0 },
                ">=" => if v1 >= v2 { 1 } else { 0 },
                "&" => v1 & v2,
                "|" => v1 | v2,
                "^" => v1 ^ v2,
                "&&" => if v1 != 0 && v2 != 0 { 1 } else { 0 },
                "||" => if v1 != 0 || v2 != 0 { 1 } else { 0 },
                _ => return Err(format!("Unsupported constant binary operator: {}", op)),
            };
            Ok(RuntimeVal::Logic(LogicVal::from_u64(res_val, 32)))
        }
        _ => Err("Invalid types in constant fold binary expression".to_string()),
    }
}

fn eval_unary_op(op: &str, val: &RuntimeVal) -> Result<RuntimeVal, String> {
    match val {
        RuntimeVal::Logic(l) => {
            let v = l.to_u64().ok_or_else(|| "Undefined logic value in constant fold".to_string())?;
            let res_val = match op {
                "-" => v.wrapping_neg(),
                "~" => !v,
                "!" => if v == 0 { 1 } else { 0 },
                _ => return Err(format!("Unsupported constant unary operator: {}", op)),
            };
            Ok(RuntimeVal::Logic(LogicVal::from_u64(res_val, 32)))
        }
        _ => Err("Invalid type in constant fold unary expression".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sv_sim::LogicVal;

    #[test]
    fn test_const_folding() {
        let mut env = HashMap::new();
        env.insert("WIDTH".to_string(), RuntimeVal::Logic(LogicVal::from_u64(8, 32)));

        // Expr: WIDTH - 1
        let expr = ExprNode::BinaryOp {
            op: "-".to_string(),
            lhs: Box::new(ExprNode::Variable("WIDTH".to_string())),
            rhs: Box::new(ExprNode::Literal("1".to_string())),
        };

        let result = fold_expression(&expr, &env).unwrap();
        if let RuntimeVal::Logic(l) = result {
            assert_eq!(l.to_u64().unwrap(), 7);
        } else {
            panic!("Expected logic value result");
        }
    }

    #[test]
    fn test_clog2() {
        let env = HashMap::new();
        // $clog2(8) => 3
        let expr = ExprNode::Call {
            instance: None,
            method_name: "$clog2".to_string(),
            args: vec![ExprNode::Literal("8".to_string())],
        };
        let result = fold_expression(&expr, &env).unwrap();
        if let RuntimeVal::Logic(l) = result {
            assert_eq!(l.to_u64().unwrap(), 3);
        } else {
            panic!("Expected logic value");
        }

        // $clog2(9) => 4
        let expr = ExprNode::Call {
            instance: None,
            method_name: "$clog2".to_string(),
            args: vec![ExprNode::Literal("9".to_string())],
        };
        let result = fold_expression(&expr, &env).unwrap();
        if let RuntimeVal::Logic(l) = result {
            assert_eq!(l.to_u64().unwrap(), 4);
        } else {
            panic!("Expected logic value");
        }
    }

    #[test]
    fn test_concat() {
        let env = HashMap::new();
        // { 2'b10, 1'b1 } => 3'b101 (5)
        let expr = ExprNode::Concat(vec![
            ExprNode::Literal("2'b10".to_string()),
            ExprNode::Literal("1'b1".to_string()),
        ]);
        let result = fold_expression(&expr, &env).unwrap();
        if let RuntimeVal::Logic(l) = result {
            assert_eq!(l.bits.len(), 3);
            assert_eq!(l.to_u64().unwrap(), 5);
        } else {
            panic!("Expected logic value");
        }
    }

    #[test]
    fn test_replication() {
        let env = HashMap::new();
        // { 3 { 2'b10 } } => 6'b101010 (42)
        let expr = ExprNode::Replication {
            count: Box::new(ExprNode::Literal("3".to_string())),
            concat: Box::new(ExprNode::Concat(vec![ExprNode::Literal("2'b10".to_string())])),
        };
        let result = fold_expression(&expr, &env).unwrap();
        if let RuntimeVal::Logic(l) = result {
            assert_eq!(l.bits.len(), 6);
            assert_eq!(l.to_u64().unwrap(), 42);
        } else {
            panic!("Expected logic value");
        }
    }
}
