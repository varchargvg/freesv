use std::collections::HashMap;
use std::sync::Arc;
use crate::value::LogicVal;
use crate::dynamic_obj::{ClassInstance, RuntimeVal, EventState, MailboxState, SemaphoreState};
use crate::scheduler::{EventScheduler, Region};
use sv_parser::ast::{VariableNode, ConstraintNode, CovergroupNode, ExprNode};

extern "C" {
    fn dlopen(filename: *const std::os::raw::c_char, flag: std::os::raw::c_int) -> *mut std::os::raw::c_void;
    fn dlsym(handle: *mut std::os::raw::c_void, symbol: *const std::os::raw::c_char) -> *mut std::os::raw::c_void;
    fn dlclose(handle: *mut std::os::raw::c_void) -> std::os::raw::c_int;
}

#[derive(Clone, Debug)]
pub struct DpiFunctionMetadata {
    pub name: String,
    pub return_type: String,
    pub arguments: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadState {
    Ready,
    Running,
    Delayed(u64),
    WaitingForJoin,
    WaitingOnEvent,
    Terminated,
}

#[derive(Debug, Clone)]
pub enum Instruction {
    PushLogic(LogicVal),
    PushString(String),
    PushNull,
    LoadVar(String),
    StoreVar(String),
    StoreField(String),
    LoadField(String),
    NewObject(String),
    NewMailbox { bound_specified: bool },
    NewSemaphore { keys_specified: bool },
    NewArray,
    Cast { dest_name: String, dest_type: String },
    CallMethod { method_name: String, num_args: usize },
    CallSuperMethod { method_name: String, num_args: usize },
    CallStaticMethod { class_name: String, method_name: String, num_args: usize },
    RunTest,
    TriggerEvent(String),
    WaitEvent(String),
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Shl,
    Shr,
    And,
    Or,
    Not,
    Xor,
    LogicalAnd,
    LogicalOr,
    LogicalNot,
    Neg,
    Equal,
    NotEqual,
    LessThan,
    LessThanOrEqual,
    GreaterThan,
    GreaterThanOrEqual,
    Jump(usize),
    BranchIfFalse(usize),
    BranchIfTrue(usize),
    Delay(u64),
    ClockDelay(usize),
    Fork(Vec<usize>),
    Join,
    Display(String),
    LoadElement,
    StoreElement,
    StoreVarNonBlocking(String),
    StoreFieldNonBlocking(String),
    StoreElementNonBlocking,
    Randomize { inline_constraints: Vec<ExprNode> },
    ConstraintMode { target_specified: bool },
    RandMode { target_specified: bool },
    DumpFile,
    DumpVars,
    RegisterAssign { lhs: String, rhs_expr: Vec<Instruction> },
    AssertProperty {
        clock: String,
        cond_expr: ExprNode,
        success_insts: Option<Vec<Instruction>>,
        fail_insts: Option<Vec<Instruction>>,
    },
    Halt,
}

#[derive(Debug, Clone)]
pub struct Process {
    pub id: usize,
    pub parent_id: Option<usize>,
    pub instructions: Arc<Vec<Instruction>>,
    pub pc: usize,
    pub stack: Vec<RuntimeVal>,
    pub state: ThreadState,
    pub active_children: usize,
    pub this_ptr: Option<Arc<ClassInstance>>,
    pub current_class: Option<String>,
}

#[derive(Clone)]
pub struct VMClass {
    pub name: String,
    pub parent: Option<String>,
    pub implements_classes: Vec<String>,
    pub is_interface_class: bool,
    pub variables: Vec<VariableNode>,
    pub methods: HashMap<String, Arc<Vec<Instruction>>>,
    pub constraints: Vec<ConstraintNode>,
    pub is_struct: bool,
    pub is_union: bool,
}

#[derive(Clone, Debug)]
pub enum NbaUpdate {
    Var {
        this_ptr: Option<Arc<ClassInstance>>,
        name: String,
        val: RuntimeVal,
    },
    Field {
        obj: Arc<ClassInstance>,
        name: String,
        val: RuntimeVal,
    },
    Element {
        array: RuntimeVal,
        index: RuntimeVal,
        val: RuntimeVal,
    },
}

use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct DependentProcess {
    pub process_id: usize,
    pub kind: DependentKind,
    pub region: Region,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DependentKind {
    Implicit,
    AnyEdge,
    Posedge,
    Negedge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeType {
    Posedge,
    Negedge,
    AnyEdge,
}

fn get_logic_val(val: &RuntimeVal) -> Option<u64> {
    match val {
        RuntimeVal::Logic(l) => l.to_u64(),
        _ => None,
    }
}

fn detect_edge(old_val: &RuntimeVal, new_val: &RuntimeVal) -> Option<EdgeType> {
    let old_u = get_logic_val(old_val);
    let new_u = get_logic_val(new_val);
    match (old_u, new_u) {
        (Some(0), Some(1)) => Some(EdgeType::Posedge),
        (Some(1), Some(0)) => Some(EdgeType::Negedge),
        (Some(o), Some(n)) if o != n => Some(EdgeType::AnyEdge),
        _ => {
            if old_val != new_val {
                Some(EdgeType::AnyEdge)
            } else {
                None
            }
        }
    }
}

fn parse_sensitivity(ev: &str) -> Vec<(String, EdgeType)> {
    let content = ev.trim().trim_start_matches('@').trim().trim_start_matches('(').trim_end_matches(')');
    let mut sens = Vec::new();
    for part in content.split("or").map(|s| s.trim()) {
        if part.is_empty() { continue; }
        let part_clean = part.trim();
        if part_clean.starts_with("posedge ") {
            let var = part_clean.strip_prefix("posedge ").unwrap().trim().to_string();
            sens.push((var, EdgeType::Posedge));
        } else if part_clean.starts_with("negedge ") {
            let var = part_clean.strip_prefix("negedge ").unwrap().trim().to_string();
            sens.push((var, EdgeType::Negedge));
        } else {
            sens.push((part_clean.to_string(), EdgeType::AnyEdge));
        }
    }
    sens
}

#[derive(Clone, Debug)]
pub struct SequenceThread {
    pub cycles_waited: usize,
    pub min_delay: usize,
    pub max_delay: usize,
    pub check_step: usize, // 0: waiting for sequence expression, 1: waiting for consequent
}

#[derive(Clone, Debug)]
pub struct AssertionTracker {
    pub clock_var: String,
    pub edge_type: EdgeType,
    pub antecedent_insts: Vec<Instruction>,
    pub sequence_op: String,
    pub sequence_insts: Option<Vec<Instruction>>,
    pub consequent_insts: Vec<Instruction>,
    pub active_threads: Vec<SequenceThread>,
    pub success_insts: Option<Vec<Instruction>>,
    pub fail_insts: Option<Vec<Instruction>>,
}

pub struct VM {
    pub processes: Vec<Process>,
    pub scheduler: EventScheduler,
    pub globals: HashMap<String, RuntimeVal>,
    pub classes: HashMap<String, VMClass>,
    pub covergroups: HashMap<String, CovergroupNode>,
    pub covergroup_instances: std::sync::Mutex<HashMap<String, HashMap<String, HashMap<String, usize>>>>,
    pub cross_instances: std::sync::Mutex<HashMap<String, HashMap<String, HashMap<String, usize>>>>,
    pub next_pid: usize,
    pub clk_waiters: Vec<(usize, usize)>,
    pub nba_updates: Vec<NbaUpdate>,
    
    // Phase 3 fields
    pub dependents: HashMap<String, Vec<DependentProcess>>,
    pub last_values: HashMap<String, RuntimeVal>,
    pub vcd_enabled: bool,
    pub vcd_file_path: Option<String>,
    pub vcd_changes: Vec<(u64, String, RuntimeVal)>,
    
    // DPI fields
    pub dpi_functions: HashMap<String, DpiFunctionMetadata>,
    pub loaded_libs: Vec<usize>,
    
    // SVA fields
    pub assertion_trackers: Vec<AssertionTracker>,
}

impl Drop for VM {
    fn drop(&mut self) {
        for &lib_handle in &self.loaded_libs {
            unsafe {
                dlclose(lib_handle as *mut std::os::raw::c_void);
            }
        }
    }
}

impl VM {
    pub fn new() -> Self {
        Self {
            processes: Vec::new(),
            scheduler: EventScheduler::new(),
            globals: HashMap::new(),
            classes: HashMap::new(),
            covergroups: HashMap::new(),
            covergroup_instances: std::sync::Mutex::new(HashMap::new()),
            cross_instances: std::sync::Mutex::new(HashMap::new()),
            next_pid: 0,
            clk_waiters: Vec::new(),
            nba_updates: Vec::new(),
            dependents: HashMap::new(),
            last_values: HashMap::new(),
            vcd_enabled: false,
            vcd_file_path: None,
            vcd_changes: Vec::new(),
            dpi_functions: HashMap::new(),
            loaded_libs: Vec::new(),
            assertion_trackers: Vec::new(),
        }
    }

    pub fn serialize_val(&self, val: &RuntimeVal, buf: &mut Vec<i64>, c_strings: &mut Vec<std::ffi::CString>) {
        match val {
            RuntimeVal::Logic(logic) => {
                buf.push(logic.to_u64().unwrap_or(0) as i64);
            }
            RuntimeVal::String(s) => {
                let c_str = std::ffi::CString::new(s.as_str()).unwrap();
                buf.push(c_str.as_ptr() as i64);
                c_strings.push(c_str);
            }
            RuntimeVal::Array(arr) => {
                let elements = arr.lock().unwrap();
                for elem in elements.iter() {
                    self.serialize_val(elem, buf, c_strings);
                }
            }
            RuntimeVal::Object(obj) => {
                if let Some(cls) = self.classes.get(&obj.class_name) {
                    for var in &cls.variables {
                        if let Some(fval) = obj.get_field(&var.name) {
                            self.serialize_val(&fval, buf, c_strings);
                        } else {
                            buf.push(0);
                        }
                    }
                } else {
                    let fields = obj.fields.lock().unwrap();
                    let mut keys: Vec<&String> = fields.keys().collect();
                    keys.sort();
                    for k in keys {
                        self.serialize_val(&fields[k], buf, c_strings);
                    }
                }
            }
            _ => {
                buf.push(0);
            }
        }
    }

    pub fn deserialize_val(&self, buf: &[i64], offset: &mut usize, val: &mut RuntimeVal) {
        match val {
            RuntimeVal::Logic(logic) => {
                if *offset < buf.len() {
                    let val_u64 = buf[*offset] as u64;
                    *logic = LogicVal::from_u64(val_u64, logic.bits.len());
                    *offset += 1;
                }
            }
            RuntimeVal::String(s) => {
                if *offset < buf.len() {
                    let ptr = buf[*offset] as *const std::os::raw::c_char;
                    if !ptr.is_null() {
                        unsafe {
                            let c_str = std::ffi::CStr::from_ptr(ptr);
                            *s = c_str.to_string_lossy().into_owned();
                        }
                    }
                    *offset += 1;
                }
            }
            RuntimeVal::Array(arr) => {
                let mut elements = arr.lock().unwrap();
                for elem in elements.iter_mut() {
                    self.deserialize_val(buf, offset, elem);
                }
            }
            RuntimeVal::Object(obj) => {
                if let Some(cls) = self.classes.get(&obj.class_name) {
                    for var in &cls.variables {
                        if let Some(mut fval) = obj.get_field(&var.name) {
                            self.deserialize_val(buf, offset, &mut fval);
                            obj.set_field(&var.name, fval);
                        }
                    }
                } else {
                    let mut fields = obj.fields.lock().unwrap();
                    let mut keys: Vec<String> = fields.keys().cloned().collect();
                    keys.sort();
                    for k in keys {
                        if let Some(mut fval) = fields.get(&k).cloned() {
                            self.deserialize_val(buf, offset, &mut fval);
                            fields.insert(k, fval);
                        }
                    }
                }
            }
            _ => {
                if *offset < buf.len() {
                    *offset += 1;
                }
            }
        }
    }

    pub fn eval_expression_insts(&mut self, insts: Vec<Instruction>) -> RuntimeVal {
        let mut full_insts = insts;
        full_insts.push(Instruction::Halt);
        let pid = self.register_process_no_schedule(full_insts);
        self.execute_process(pid);
        self.processes[pid].stack.last().cloned().unwrap_or(RuntimeVal::Null)
    }

    pub fn execute_assertion_action(&mut self, insts: &Option<Vec<Instruction>>, default_msg: &str) {
        if let Some(ref action_insts) = insts {
            let mut full_insts = action_insts.clone();
            full_insts.push(Instruction::Halt);
            let pid = self.register_process_no_schedule(full_insts);
            self.execute_process(pid);
        } else {
            println!("{}", default_msg);
        }
    }

    pub fn tick_assertions(&mut self, clock_var: &str, edge: EdgeType) {
        let mut trackers = std::mem::take(&mut self.assertion_trackers);
        for tracker in &mut trackers {
            if tracker.clock_var == clock_var && tracker.edge_type == edge {
                let mut next_threads = Vec::new();
                for mut thread in tracker.active_threads.drain(..) {
                    thread.cycles_waited += 1;
                    if thread.check_step == 0 {
                        let seq_val = if let Some(ref seq_insts) = tracker.sequence_insts {
                            self.eval_expression_insts(seq_insts.clone()).is_true()
                        } else {
                            true
                        };
                        
                        if seq_val && thread.cycles_waited >= thread.min_delay && thread.cycles_waited <= thread.max_delay {
                            thread.check_step = 1;
                            thread.cycles_waited = 0;
                            next_threads.push(thread);
                        } else if thread.cycles_waited < thread.max_delay {
                            next_threads.push(thread);
                        } else {
                            self.execute_assertion_action(&tracker.fail_insts, "Temporal sequence failed to match");
                        }
                    } else if thread.check_step == 1 {
                        let cons_val = self.eval_expression_insts(tracker.consequent_insts.clone()).is_true();
                        if cons_val {
                            self.execute_assertion_action(&tracker.success_insts, "Assertion succeeded");
                        } else {
                            self.execute_assertion_action(&tracker.fail_insts, "Consequent check failed");
                        }
                    }
                }
                tracker.active_threads = next_threads;

                let ant_val = self.eval_expression_insts(tracker.antecedent_insts.clone()).is_true();
                if ant_val {
                    let (min_delay, max_delay) = parse_delay_range(&tracker.sequence_op);
                    if tracker.sequence_insts.is_none() && tracker.sequence_op.is_empty() {
                        let cons_val = self.eval_expression_insts(tracker.consequent_insts.clone()).is_true();
                        if cons_val {
                            self.execute_assertion_action(&tracker.success_insts, "Assertion succeeded");
                        } else {
                            self.execute_assertion_action(&tracker.fail_insts, "Implication check failed");
                        }
                    } else {
                        tracker.active_threads.push(SequenceThread {
                            cycles_waited: 0,
                            min_delay,
                            max_delay,
                            check_step: 0,
                        });
                    }
                }
            }
        }
        self.assertion_trackers = trackers;
    }

    pub fn update_global_var(&mut self, name: &str, val: RuntimeVal) {
        let old_val = self.globals.get(name).cloned().unwrap_or(RuntimeVal::Null);
        if old_val != val {
            self.globals.insert(name.to_string(), val.clone());
            self.trigger_value_change(name, &old_val, &val);
        }
    }

    pub fn update_field(&mut self, obj: &Arc<ClassInstance>, field_name: &str, val: RuntimeVal) {
        let old_val = obj.get_field(field_name).unwrap_or(RuntimeVal::Null);
        if old_val != val {
            obj.set_field(field_name, val.clone());
            let name = if let Some(gname) = self.find_global_name_for_object(obj) {
                format!("{}.{}", gname, field_name)
            } else {
                field_name.to_string()
            };
            self.trigger_value_change(&name, &old_val, &val);
        }
    }

    pub fn find_global_name_for_object(&self, obj: &Arc<ClassInstance>) -> Option<String> {
        for (name, val) in &self.globals {
            if let RuntimeVal::Object(o) = val {
                if Arc::ptr_eq(o, obj) {
                    return Some(name.clone());
                }
            }
        }
        None
    }

    pub fn trigger_value_change(&mut self, name: &str, old_val: &RuntimeVal, new_val: &RuntimeVal) {
        if self.vcd_enabled {
            self.vcd_changes.push((self.scheduler.current_time(), name.to_string(), new_val.clone()));
        }
        
        let edge = detect_edge(old_val, new_val);
        
        if let Some(deps) = self.dependents.get(name).cloned() {
            let current_time = self.scheduler.current_time();
            for dep in deps {
                let should_trigger = match dep.kind {
                    DependentKind::Implicit | DependentKind::AnyEdge => {
                        old_val != new_val
                    }
                    DependentKind::Posedge => {
                        edge == Some(EdgeType::Posedge)
                    }
                    DependentKind::Negedge => {
                        edge == Some(EdgeType::Negedge)
                    }
                };
                if should_trigger {
                    if dep.process_id < self.processes.len() {
                        self.processes[dep.process_id].pc = 0;
                        self.processes[dep.process_id].state = ThreadState::Ready;
                        self.scheduler.schedule(current_time, dep.region, dep.process_id);
                    }
                }
            }
        }
    }

    pub fn register_process_no_schedule(&mut self, instructions: Vec<Instruction>) -> usize {
        let pid = self.next_pid;
        self.next_pid += 1;
        
        let proc = Process {
            id: pid,
            parent_id: None,
            instructions: Arc::new(instructions),
            pc: 0,
            stack: Vec::new(),
            state: ThreadState::WaitingOnEvent,
            active_children: 0,
            this_ptr: None,
            current_class: None,
        };
        
        self.processes.push(proc);
        pid
    }

    pub fn register_continuous_assign(&mut self, lhs: String, rhs_expr: Vec<Instruction>) {
        let mut insts = rhs_expr.clone();
        insts.push(Instruction::StoreVar(lhs.clone()));
        insts.push(Instruction::Halt);
        
        let mut deps = Vec::new();
        for inst in &insts {
            if let Instruction::LoadVar(name) = inst {
                if name != "this" && name != "super" {
                    deps.push(name.clone());
                }
            }
        }
        
        let pid = self.register_process(insts);
        
        for dep in deps {
            self.dependents.entry(dep).or_default().push(DependentProcess {
                process_id: pid,
                kind: DependentKind::Implicit,
                region: Region::Active,
            });
        }
    }

    pub fn register_always_comb(&mut self, body_insts: Vec<Instruction>) {
        let mut insts = body_insts.clone();
        if insts.is_empty() || !matches!(insts.last(), Some(Instruction::Halt)) {
            insts.push(Instruction::Halt);
        }
        
        let mut deps = Vec::new();
        for inst in &insts {
            if let Instruction::LoadVar(name) = inst {
                if name != "this" && name != "super" {
                    deps.push(name.clone());
                }
            }
        }
        
        let pid = self.register_process(insts);
        
        for dep in deps {
            self.dependents.entry(dep).or_default().push(DependentProcess {
                process_id: pid,
                kind: DependentKind::Implicit,
                region: Region::Active,
            });
        }
    }

    pub fn register_always_ff(&mut self, event_control: &str, body_insts: Vec<Instruction>) {
        let mut insts = body_insts.clone();
        if insts.is_empty() || !matches!(insts.last(), Some(Instruction::Halt)) {
            insts.push(Instruction::Halt);
        }
        
        let pid = self.register_process_no_schedule(insts);
        
        let sens = parse_sensitivity(event_control);
        for (var, edge_type) in sens {
            let kind = match edge_type {
                EdgeType::Posedge => DependentKind::Posedge,
                EdgeType::Negedge => DependentKind::Negedge,
                EdgeType::AnyEdge => DependentKind::AnyEdge,
            };
            self.dependents.entry(var).or_default().push(DependentProcess {
                process_id: pid,
                kind,
                region: Region::Active,
            });
        }
    }

    pub fn register_dpi_import(&mut self, name: String, return_type: String, arguments: Vec<String>) {
        self.dpi_functions.insert(name.clone(), DpiFunctionMetadata {
            name,
            return_type,
            arguments,
        });
    }

    pub fn load_dpi_library(&mut self, lib_path: &str) -> bool {
        use std::ffi::CString;
        let c_path = match CString::new(lib_path) {
            Ok(p) => p,
            Err(_) => return false,
        };
        unsafe {
            let handle = dlopen(c_path.as_ptr(), 2);
            if !handle.is_null() {
                self.loaded_libs.push(handle as usize);
                true
            } else {
                false
            }
        }
    }

    pub fn register_assert_property(
        &mut self,
        clock: String,
        cond_expr: ExprNode,
        success_insts: Option<Vec<Instruction>>,
        fail_insts: Option<Vec<Instruction>>,
    ) {
        if let Some((ant_expr, seq_op, seq_expr, cons_expr)) = analyze_temporal_expr(&cond_expr) {
            let mut ant_insts = Vec::new();
            crate::compiler::Compiler::compile_expression(&ant_expr, &mut ant_insts);
            
            let seq_insts = seq_expr.map(|expr| {
                let mut insts = Vec::new();
                crate::compiler::Compiler::compile_expression(&expr, &mut insts);
                insts
            });
            
            let mut cons_insts = Vec::new();
            crate::compiler::Compiler::compile_expression(&cons_expr, &mut cons_insts);
            
            let sens = parse_sensitivity(&clock);
            let edge = if !sens.is_empty() {
                match sens[0].1 {
                    EdgeType::Posedge => EdgeType::Posedge,
                    EdgeType::Negedge => EdgeType::Negedge,
                    EdgeType::AnyEdge => EdgeType::AnyEdge,
                }
            } else {
                EdgeType::Posedge
            };
            
            let clock_var = if !sens.is_empty() {
                sens[0].0.clone()
            } else {
                "".to_string()
            };
            
            self.assertion_trackers.push(AssertionTracker {
                clock_var,
                edge_type: edge,
                antecedent_insts: ant_insts,
                sequence_op: seq_op,
                sequence_insts: seq_insts,
                consequent_insts: cons_insts,
                active_threads: Vec::new(),
                success_insts,
                fail_insts,
            });
        } else {
            let mut cond_insts = Vec::new();
            crate::compiler::Compiler::compile_expression(&cond_expr, &mut cond_insts);
            
            let mut insts = Vec::new();
            insts.extend(cond_insts);
            
            let branch_idx = insts.len();
            insts.push(Instruction::Halt);
            
            if let Some(success) = success_insts {
                insts.extend(success);
            }
            
            let jump_idx = insts.len();
            insts.push(Instruction::Halt);
            
            let else_start_pc = insts.len();
            insts[branch_idx] = Instruction::BranchIfFalse(else_start_pc);
            
            if let Some(fail) = fail_insts {
                insts.extend(fail);
            } else {
                insts.push(Instruction::Display("Assertion Failed!".to_string()));
            }
            
            let end_pc = insts.len();
            insts[jump_idx] = Instruction::Jump(end_pc);
            insts.push(Instruction::Halt);
            
            let pid = self.register_process_no_schedule(insts);
            
            let sens = parse_sensitivity(&clock);
            for (var, edge_type) in sens {
                let kind = match edge_type {
                    EdgeType::Posedge => DependentKind::Posedge,
                    EdgeType::Negedge => DependentKind::Negedge,
                    EdgeType::AnyEdge => DependentKind::AnyEdge,
                };
                self.dependents.entry(var).or_default().push(DependentProcess {
                    process_id: pid,
                    kind,
                    region: Region::Observed,
                });
            }
        }
    }

    pub fn write_vcd(&self) {
        if let Some(ref path_str) = self.vcd_file_path {
            use std::fs::File;
            use std::io::Write;
            if let Ok(mut file) = File::create(path_str) {
                let mut signals = Vec::new();
                let mut signal_set = std::collections::HashSet::new();
                for (_, name, _) in &self.vcd_changes {
                    if signal_set.insert(name.clone()) {
                        signals.push(name.clone());
                    }
                }
                
                let mut sig_to_id = HashMap::new();
                let mut sig_to_width = HashMap::new();
                for (idx, sig) in signals.iter().enumerate() {
                    let id = format!("v{}", idx);
                    sig_to_id.insert(sig.clone(), id);
                    
                    let mut width = 1;
                    for (_, name, val) in &self.vcd_changes {
                        if name == sig {
                            if let RuntimeVal::Logic(l) = val {
                                width = l.bits.len();
                                break;
                            }
                        }
                    }
                    sig_to_width.insert(sig.clone(), width);
                }
                
                writeln!(file, "$date").unwrap();
                writeln!(file, "   June 26, 2026.").unwrap();
                writeln!(file, "$end").unwrap();
                writeln!(file, "$version").unwrap();
                writeln!(file, "   FreeSV Simulator").unwrap();
                writeln!(file, "$end").unwrap();
                writeln!(file, "$timescale").unwrap();
                writeln!(file, "   1ns").unwrap();
                writeln!(file, "$end").unwrap();
                writeln!(file, "$scope module top $end").unwrap();
                for sig in &signals {
                    let id = &sig_to_id[sig];
                    let width = sig_to_width[sig];
                    writeln!(file, "$var reg {} {} {} $end", width, id, sig).unwrap();
                }
                writeln!(file, "$upscope $end").unwrap();
                writeln!(file, "$enddefinitions $end").unwrap();
                
                let mut time_groups: BTreeMap<u64, Vec<(&String, &RuntimeVal)>> = BTreeMap::new();
                for (time, name, val) in &self.vcd_changes {
                    time_groups.entry(*time).or_default().push((name, val));
                }
                
                for (time, changes) in time_groups {
                    writeln!(file, "#{}", time).unwrap();
                    for (name, val) in changes {
                        let id = &sig_to_id[name.as_str()];
                        let width = sig_to_width[name.as_str()];
                        match val {
                            RuntimeVal::Logic(logic_val) => {
                                let mut bits_str = String::new();
                                for b in &logic_val.bits {
                                    bits_str.push(b.to_char());
                                }
                                if width == 1 {
                                    writeln!(file, "{}{}", bits_str, id).unwrap();
                                } else {
                                    writeln!(file, "b{} {}", bits_str, id).unwrap();
                                }
                            }
                            _ => {
                                if width == 1 {
                                    writeln!(file, "0{}", id).unwrap();
                                } else {
                                    writeln!(file, "b0 {}", id).unwrap();
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn create_default_val(&self, data_type: &str, is_associative: bool, array_size: Option<usize>) -> RuntimeVal {
        if is_associative {
            return RuntimeVal::AssociativeArray(Arc::new(std::sync::Mutex::new(HashMap::new())));
        }
        if let Some(size) = array_size {
            let elem = self.create_default_val(data_type, false, None);
            let elements = vec![elem; size];
            return RuntimeVal::Array(Arc::new(std::sync::Mutex::new(elements)));
        }
        if let Some(cls) = self.classes.get(data_type) {
            if cls.is_struct || cls.is_union {
                let obj = Arc::new(ClassInstance::new(data_type));
                let mut curr_name = data_type.to_string();
                while let Some(c) = self.classes.get(&curr_name) {
                    for var in &c.variables {
                        let init_val = self.create_default_val(&var.data_type, var.is_associative, var.array_size);
                        obj.set_field(&var.name, init_val);
                    }
                    if let Some(ref parent) = c.parent {
                        curr_name = parent.clone();
                    } else {
                        break;
                    }
                }
                return RuntimeVal::Object(obj);
            } else {
                return RuntimeVal::Null;
            }
        }
        if data_type == "event" {
            return RuntimeVal::Event(Arc::new(std::sync::Mutex::new(EventState::new())));
        }
        if data_type == "string" {
            return RuntimeVal::String("".to_string());
        }
        if data_type == "mailbox" || data_type == "semaphore" {
            return RuntimeVal::Null;
        }
        // Default to logic val with X
        RuntimeVal::Logic(LogicVal::new_width(32, crate::value::State4::X))
    }

    pub fn register_class(
        &mut self,
        name: &str,
        parent: Option<String>,
        variables: Vec<VariableNode>,
        methods: HashMap<String, Vec<Instruction>>,
        constraints: Vec<ConstraintNode>,
        is_struct: bool,
    ) {
        self.register_class_complete(name, parent, Vec::new(), false, variables, methods, constraints, is_struct, false);
    }

    pub fn register_class_full(
        &mut self,
        name: &str,
        parent: Option<String>,
        variables: Vec<VariableNode>,
        methods: HashMap<String, Vec<Instruction>>,
        constraints: Vec<ConstraintNode>,
        is_struct: bool,
        is_union: bool,
    ) {
        self.register_class_complete(name, parent, Vec::new(), false, variables, methods, constraints, is_struct, is_union);
    }

    pub fn register_class_complete(
        &mut self,
        name: &str,
        parent: Option<String>,
        implements_classes: Vec<String>,
        is_interface_class: bool,
        variables: Vec<VariableNode>,
        methods: HashMap<String, Vec<Instruction>>,
        constraints: Vec<ConstraintNode>,
        is_struct: bool,
        is_union: bool,
    ) {
        let methods_arc = methods.into_iter().map(|(k, v)| (k, Arc::new(v))).collect();
        self.classes.insert(name.to_string(), VMClass {
            name: name.to_string(),
            parent,
            implements_classes,
            is_interface_class,
            variables,
            methods: methods_arc,
            constraints,
            is_struct,
            is_union,
        });
    }

    pub fn register_covergroup(&mut self, cg: CovergroupNode) {
        self.covergroups.insert(cg.name.clone(), cg);
    }

    fn eval_expr_to_val(&self, expr: &ExprNode, this_obj: Option<&Arc<ClassInstance>>, fallback_obj: Option<&Arc<ClassInstance>>) -> Option<RuntimeVal> {
        match expr {
            ExprNode::Literal(s) => Some(RuntimeVal::String(s.clone())),
            ExprNode::Variable(name) => {
                if let Some(obj) = this_obj {
                    let fields = obj.fields.lock().unwrap();
                    if let Some(val) = fields.get(name) {
                        return Some(val.clone());
                    }
                }
                if let Some(obj) = fallback_obj {
                    let fields = obj.fields.lock().unwrap();
                    if let Some(val) = fields.get(name) {
                        return Some(val.clone());
                    }
                }
                self.globals.get(name).cloned()
            }
            ExprNode::MemberSelect { receiver, field } => {
                if let Some(RuntimeVal::Object(ref obj)) = self.eval_expr_to_val(receiver, this_obj, fallback_obj) {
                    let fields = obj.fields.lock().unwrap();
                    if let Some(val) = fields.get(field) {
                        return Some(val.clone());
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn eval_expr(&self, expr: &ExprNode, this_obj: Option<&Arc<ClassInstance>>, fallback_obj: Option<&Arc<ClassInstance>>) -> Option<i64> {
        match expr {
            ExprNode::Literal(s) => s.parse::<i64>().ok(),
            ExprNode::Variable(name) => {
                if let Some(obj) = this_obj {
                    let fields = obj.fields.lock().unwrap();
                    if let Some(val) = fields.get(name) {
                        if let RuntimeVal::Logic(ref lval) = val {
                            return lval.to_u64().map(|v| v as i64);
                        }
                    }
                }
                if let Some(obj) = fallback_obj {
                    let fields = obj.fields.lock().unwrap();
                    if let Some(val) = fields.get(name) {
                        if let RuntimeVal::Logic(ref lval) = val {
                            return lval.to_u64().map(|v| v as i64);
                        }
                    }
                }
                if let Some(RuntimeVal::Logic(ref lval)) = self.globals.get(name) {
                    return lval.to_u64().map(|v| v as i64);
                }
                None
            }
            ExprNode::MemberSelect { receiver, field } => {
                if let Some(rcv_val) = self.eval_expr_to_val(receiver, this_obj, fallback_obj) {
                    if let RuntimeVal::Object(ref obj) = rcv_val {
                        let fields = obj.fields.lock().unwrap();
                        if let Some(val) = fields.get(field) {
                            if let RuntimeVal::Logic(ref lval) = val {
                                return lval.to_u64().map(|v| v as i64);
                            }
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn print_coverage_report(&self) {
        let cg_instances = self.covergroup_instances.lock().unwrap();
        let cross_insts = self.cross_instances.lock().unwrap();
        if self.covergroups.is_empty() && cg_instances.is_empty() {
            return;
        }

        println!("\n==================================================");
        println!("            FUNCTIONAL COVERAGE REPORT            ");
        println!("==================================================");

        for (cg_name, cg) in &self.covergroups {
            println!("\nCovergroup: {}", cg_name);
            
            let inst_data = cg_instances.get(cg_name);
            let mut total_bins = 0;
            let mut covered_bins = 0;

            for cp in &cg.coverpoints {
                println!("  Coverpoint: {} (Target: {:?})", cp.name, cp.target);
                let cp_inst = inst_data.and_then(|id| id.get(&cp.name));
                
                for bin in &cp.bins {
                    total_bins += 1;
                    let hits = cp_inst.and_then(|ci| ci.get(&bin.name)).cloned().unwrap_or(0);
                    if hits > 0 {
                        covered_bins += 1;
                    }
                    let range_str = if let Some((min, max)) = bin.range {
                        format!(" [{}:{}]", min, max)
                    } else if let Some(v) = bin.single_val {
                        format!(" {}", v)
                    } else {
                        " (default)".to_string()
                    };
                    println!("    Bin '{}'{:<15} : Hits = {:<4} Status = {}", bin.name, range_str, hits, if hits > 0 { "COVERED" } else { "ZERO" });
                }
            }

            // Crosses
            let cross_data = cross_insts.get(cg_name);
            for cross in &cg.crosses {
                let cross_name = cross.join("_x_");
                println!("  Cross Coverpoint: {}", cross_name);
                let cross_inst = cross_data.and_then(|cd| cd.get(&cross_name));
                if let Some(ci) = cross_inst {
                    for (combo, hits) in ci {
                        println!("    Combo {:<22} : Hits = {:<4}", combo, hits);
                    }
                } else {
                    println!("    No combinations hit.");
                }
            }

            let cg_cov = if total_bins > 0 {
                (covered_bins as f64 / total_bins as f64) * 100.0
            } else {
                0.0
            };
            println!("  Covergroup '{}' Total Coverage: {:.2}%", cg_name, cg_cov);
        }
        println!("\n==================================================");
    }

    fn expr_to_smt(&self, expr: &ExprNode) -> Option<String> {
        match expr {
            ExprNode::Literal(s) => {
                if s.contains("'d") {
                    let parts: Vec<&str> = s.split("'d").collect();
                    if parts.len() == 2 {
                        return Some(parts[1].to_string());
                    }
                }
                if s.contains("'h") {
                    let parts: Vec<&str> = s.split("'h").collect();
                    if parts.len() == 2 {
                        if let Ok(val) = u64::from_str_radix(parts[1], 16) {
                            return Some(val.to_string());
                        }
                    }
                }
                if s.contains("'b") {
                    let parts: Vec<&str> = s.split("'b").collect();
                    if parts.len() == 2 {
                        if let Ok(val) = u64::from_str_radix(parts[1], 2) {
                            return Some(val.to_string());
                        }
                    }
                }
                if s.chars().all(|c| c.is_ascii_digit() || c == '-') {
                    return Some(s.clone());
                }
                None
            }
            ExprNode::Variable(name) => Some(name.clone()),
            ExprNode::MemberSelect { .. } => {
                if let Some(flat_name) = self.flatten_expr_name(expr) {
                    Some(flat_name)
                } else {
                    None
                }
            }
            ExprNode::BinaryOp { op, lhs, rhs } => {
                let lhs_smt = self.expr_to_smt(lhs)?;
                if op == "inside" {
                    if let ExprNode::Literal(ref range_str) = &**rhs {
                        return self.parse_inside_to_smt(&lhs_smt, range_str);
                    }
                    return None;
                }
                let rhs_smt = self.expr_to_smt(rhs)?;
                match op.as_str() {
                    "+" | "-" | "*" | "/" | "%" => {
                        let smt_op = if op == "%" { "mod" } else { op.as_str() };
                        Some(format!("({} {} {})", smt_op, lhs_smt, rhs_smt))
                    }
                    "==" => Some(format!("(= {} {})", lhs_smt, rhs_smt)),
                    "!=" => Some(format!("(not (= {} {}))", lhs_smt, rhs_smt)),
                    "<" => Some(format!("(< {} {})", lhs_smt, rhs_smt)),
                    "<=" => Some(format!("(<= {} {})", lhs_smt, rhs_smt)),
                    ">" => Some(format!("(> {} {})", lhs_smt, rhs_smt)),
                    ">=" => Some(format!("(>= {} {})", lhs_smt, rhs_smt)),
                    "&&" => Some(format!("(and {} {})", lhs_smt, rhs_smt)),
                    "||" => Some(format!("(or {} {})", lhs_smt, rhs_smt)),
                    _ => None,
                }
            }
            ExprNode::UnaryOp { op, expr } => {
                let expr_smt = self.expr_to_smt(expr)?;
                match op.as_str() {
                    "!" => Some(format!("(not {})", expr_smt)),
                    "-" => Some(format!("(- {})", expr_smt)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn flatten_expr_name(&self, expr: &ExprNode) -> Option<String> {
        match expr {
            ExprNode::Variable(name) => Some(name.clone()),
            ExprNode::MemberSelect { receiver, field } => {
                let rec_name = self.flatten_expr_name(receiver)?;
                Some(format!("{}_{}", rec_name, field))
            }
            _ => None,
        }
    }

    fn collect_variables_in_expr(&self, expr: &ExprNode, vars: &mut std::collections::HashSet<String>) {
        match expr {
            ExprNode::Variable(name) => {
                vars.insert(name.clone());
            }
            ExprNode::MemberSelect { .. } => {
                if let Some(flat_name) = self.flatten_expr_name(expr) {
                    vars.insert(flat_name);
                }
            }
            ExprNode::BinaryOp { lhs, rhs, .. } => {
                self.collect_variables_in_expr(lhs, vars);
                self.collect_variables_in_expr(rhs, vars);
            }
            ExprNode::UnaryOp { expr, .. } => {
                self.collect_variables_in_expr(expr, vars);
            }
            _ => {}
        }
    }

    fn parse_inside_to_smt(&self, var_name: &str, range_str: &str) -> Option<String> {
        let clean_str = range_str.replace(" ", "");
        let content = if clean_str.starts_with('{') && clean_str.ends_with('}') {
            &clean_str[1..clean_str.len()-1]
        } else {
            &clean_str
        };
        
        let parts: Vec<&str> = content.split(',').collect();
        let mut or_parts = Vec::new();
        for part in parts {
            if part.starts_with('[') && part.ends_with(']') {
                let range_part = &part[1..part.len()-1];
                let sub_parts: Vec<&str> = range_part.split(':').collect();
                if sub_parts.len() == 2 {
                    if let (Ok(min_v), Ok(max_v)) = (sub_parts[0].parse::<i64>(), sub_parts[1].parse::<i64>()) {
                        or_parts.push(format!("(and (>= {} {}) (<= {} {}))", var_name, min_v, var_name, max_v));
                    }
                }
            } else if let Ok(val) = part.parse::<i64>() {
                or_parts.push(format!("(= {} {})", var_name, val));
            }
        }
        
        if or_parts.is_empty() {
            None
        } else if or_parts.len() == 1 {
            Some(or_parts[0].clone())
        } else {
            Some(format!("(or {})", or_parts.join(" ")))
        }
    }

    fn solve_constraints_with_z3(
        &self,
        rand_fields: &[String],
        constraints: &[ConstraintNode],
        seed: u64,
    ) -> Option<HashMap<String, i64>> {
        use std::process::{Command, Stdio};
        use std::io::Write;
        
        let mut smt = String::new();
        
        let mut vars_to_declare = std::collections::HashSet::new();
        for f in rand_fields {
            vars_to_declare.insert(f.clone());
        }
        
        let mut assertions = Vec::new();
        for constraint in constraints {
            for expr in &constraint.exprs {
                if let Some(smt_expr) = self.expr_to_smt(expr) {
                    assertions.push(format!("(assert {})", smt_expr));
                    self.collect_variables_in_expr(expr, &mut vars_to_declare);
                }
            }
        }
        
        // Declare variables
        for var in &vars_to_declare {
            smt.push_str(&format!("(declare-const {} Int)\n", var));
        }
        
        // Add assertions
        for ass in assertions {
            smt.push_str(&format!("{}\n", ass));
        }
        
        // Add random optimization objectives
        let mut current_seed = seed;
        let mut minimize_parts = Vec::new();
        for var in &vars_to_declare {
            current_seed = current_seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let rand_target = ((current_seed >> 32) as i64).abs() % 1000;
            minimize_parts.push(format!("(ite (>= (- {} {}) 0) (- {} {}) (- {} {}))", var, rand_target, var, rand_target, rand_target, var));
        }
        
        if !minimize_parts.is_empty() {
            if minimize_parts.len() == 1 {
                smt.push_str(&format!("(minimize {})\n", minimize_parts[0]));
            } else {
                smt.push_str(&format!("(minimize (+ {}))\n", minimize_parts.join(" ")));
            }
        }
        
        smt.push_str("(check-sat)\n");
        
        let var_list = vars_to_declare.iter().cloned().collect::<Vec<String>>().join(" ");
        smt.push_str(&format!("(get-value ({}))\n", var_list));
        
        let mut child = Command::new("z3")
            .arg("-in")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
            
        {
            let stdin = child.stdin.as_mut()?;
            stdin.write_all(smt.as_bytes()).ok()?;
        }
        
        let output = child.wait_with_output().ok()?;
        if !output.status.success() {
            return None;
        }
        
        let stdout_str = String::from_utf8_lossy(&output.stdout);
        let lines: Vec<&str> = stdout_str.lines().collect();
        if lines.is_empty() || lines[0].trim() != "sat" {
            return None;
        }
        
        let mut results = HashMap::new();
        let val_data = lines[1..].join(" ");
        let clean_data = val_data.replace("(", " ( ").replace(")", " ) ");
        let tokens: Vec<&str> = clean_data.split_whitespace().collect();
        
        let mut idx = 0;
        while idx < tokens.len() {
            if tokens[idx] == "(" && idx + 3 < tokens.len() && tokens[idx+1] != "(" {
                let var_name = tokens[idx+1].to_string();
                let mut val_str = tokens[idx+2].to_string();
                if val_str == "-" && idx + 4 < tokens.len() && tokens[idx+3].chars().all(|c| c.is_ascii_digit()) {
                    val_str = format!("-{}", tokens[idx+3]);
                    idx += 2;
                }
                if let Ok(val) = val_str.parse::<i64>() {
                    results.insert(var_name, val);
                }
                idx += 4;
            } else {
                idx += 1;
            }
        }
        
        Some(results)
    }

    pub fn register_process(&mut self, instructions: Vec<Instruction>) -> usize {
        let pid = self.next_pid;
        self.next_pid += 1;
        
        let proc = Process {
            id: pid,
            parent_id: None,
            instructions: Arc::new(instructions),
            pc: 0,
            stack: Vec::new(),
            state: ThreadState::Ready,
            active_children: 0,
            this_ptr: None,
            current_class: None,
        };
        
        self.processes.push(proc);
        self.scheduler.schedule(0, Region::Active, pid);
        pid
    }

    pub fn run(&mut self) {
        while let Some(event) = self.scheduler.pop_next() {
            let pid = event.process_id;
            let current_time = event.time;

            // If we entered the NBA or ReNBA region, flush all pending
            // non-blocking updates before processing region events.
            // NBA flushes design-domain updates (from Active region).
            // ReNBA flushes program/checker-domain updates (from Reactive region).
            if event.region == Region::NBA || event.region == Region::ReNBA {
                self.flush_nba_updates();
            }

            if pid >= self.processes.len() {
                continue;
            }

            let mut state = self.processes[pid].state;

            if let ThreadState::Delayed(wake_time) = state {
                if current_time >= wake_time {
                    state = ThreadState::Ready;
                    self.processes[pid].state = ThreadState::Ready;
                } else {
                    self.scheduler.schedule(wake_time, Region::Active, pid);
                    continue;
                }
            }

            if state == ThreadState::Ready {
                self.processes[pid].state = ThreadState::Running;
                self.execute_process(pid);
            }
        }

        // Flush any remaining NBA updates that were queued but never drained
        // (e.g. if the last event was in the Active region).
        if !self.nba_updates.is_empty() {
            self.flush_nba_updates();
        }

        self.print_coverage_report();
        self.write_vcd();
    }

    /// Apply all pending non-blocking assignment updates.
    ///
    /// Per IEEE 1800-2017 §4.4, NBA updates are evaluated during the Active
    /// region (RHS sampled, update queued) and applied atomically during the
    /// NBA region. This ensures that:
    ///
    /// ```sv
    /// always @(posedge clk) begin
    ///     a <= b;  // samples current b
    ///     b <= a;  // samples current a
    /// end
    /// ```
    ///
    /// correctly swaps a and b without race conditions.
    fn flush_nba_updates(&mut self) {
        let updates = std::mem::take(&mut self.nba_updates);
        for update in updates {
            match update {
                NbaUpdate::Var { this_ptr, name, val } => {
                    if let Some(this_obj) = &this_ptr {
                        let fields = this_obj.fields.lock().unwrap();
                        if fields.contains_key(&name) {
                            drop(fields);
                            self.update_field(this_obj, &name, val);
                            continue;
                        }
                    }
                    self.update_global_var(&name, val);
                }
                NbaUpdate::Field { obj, name, val } => {
                    self.update_field(&obj, &name, val);
                }
                NbaUpdate::Element { array, index, val } => {
                    match &array {
                        RuntimeVal::Array(arr) => {
                            if let RuntimeVal::Logic(idx_logic) = &index {
                                if let Some(idx) = idx_logic.to_u64() {
                                    let mut arr_lock = arr.lock().unwrap();
                                    let i = idx as usize;
                                    if i < arr_lock.len() {
                                        arr_lock[i] = val;
                                    }
                                }
                            }
                        }
                        RuntimeVal::AssociativeArray(map) => {
                            let key = index.to_string();
                            let mut map_lock = map.lock().unwrap();
                            map_lock.insert(key, val);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    pub fn execute_process(&mut self, pid: usize) {
        let instructions = Arc::clone(&self.processes[pid].instructions);
        let mut pc = self.processes[pid].pc;
        let mut stack = std::mem::take(&mut self.processes[pid].stack);
        #[allow(unused_assignments)]
        let mut state = ThreadState::Running;
        let mut active_children = self.processes[pid].active_children;
        let this_ptr = self.processes[pid].this_ptr.clone();
        let current_class = self.processes[pid].current_class.clone();

        loop {
            if pc >= instructions.len() {
                state = ThreadState::Terminated;
                break;
            }

            let inst = &instructions[pc];
            match inst {
                Instruction::PushLogic(val) => {
                    stack.push(RuntimeVal::Logic(val.clone()));
                    pc += 1;
                }
                Instruction::PushString(s) => {
                    stack.push(RuntimeVal::String(s.clone()));
                    pc += 1;
                }
                Instruction::PushNull => {
                    stack.push(RuntimeVal::Null);
                    pc += 1;
                }
                Instruction::LoadVar(name) => {
                    let mut val = RuntimeVal::Null;
                    if name == "this" || name == "super" {
                        if let Some(this_obj) = &this_ptr {
                            val = RuntimeVal::Object(Arc::clone(this_obj));
                        }
                    } else {
                        if let Some(this_obj) = &this_ptr {
                            if let Some(v) = this_obj.get_field(name) {
                                val = v;
                            }
                        }
                        if let RuntimeVal::Null = val {
                            val = self.globals.get(name).cloned().unwrap_or(RuntimeVal::Null);
                        }
                    }
                    stack.push(val);
                    pc += 1;
                }
                Instruction::StoreVar(name) => {
                    if let Some(val) = stack.pop() {
                        let mut stored = false;
                        if let Some(this_obj) = &this_ptr {
                            let fields = this_obj.fields.lock().unwrap();
                            if fields.contains_key(name) {
                                drop(fields);
                                self.update_field(this_obj, name, val.clone());
                                stored = true;
                            }
                        }
                        if !stored {
                            self.update_global_var(name, val);
                        }
                    }
                    pc += 1;
                }
                Instruction::StoreField(name) => {
                    if let (Some(RuntimeVal::Object(obj)), Some(val)) = (stack.pop(), stack.pop()) {
                        self.update_field(&obj, name, val);
                        if name == "clk" {
                            let current_time = self.scheduler.current_time();
                            let mut ready_waiters = Vec::new();
                            let mut remaining_waiters = Vec::new();
                            for (waiter_pid, mut remaining) in self.clk_waiters.drain(..) {
                                remaining = remaining.saturating_sub(1);
                                if remaining == 0 {
                                    ready_waiters.push(waiter_pid);
                                } else {
                                    remaining_waiters.push((waiter_pid, remaining));
                                }
                            }
                            self.clk_waiters = remaining_waiters;
                            for waiter_pid in ready_waiters {
                                if waiter_pid < self.processes.len() {
                                    self.processes[waiter_pid].state = ThreadState::Ready;
                                    self.scheduler.schedule(current_time, Region::Active, waiter_pid);
                                }
                            }
                        }
                    }
                    pc += 1;
                }
                Instruction::LoadField(name) => {
                    if let Some(RuntimeVal::Object(obj)) = stack.pop() {
                        let val = obj.get_field(name).unwrap_or(RuntimeVal::Null);
                        stack.push(val);
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::NewObject(class_name) => {
                    let obj = Arc::new(ClassInstance::new(class_name));
                    
                    let mut curr_name = class_name.clone();
                    while let Some(cls) = self.classes.get(&curr_name) {
                        for var in &cls.variables {
                            let init_val = self.create_default_val(&var.data_type, var.is_associative, var.array_size);
                            obj.set_field(&var.name, init_val);
                        }
                        if let Some(ref parent) = cls.parent {
                            curr_name = parent.clone();
                        } else {
                            break;
                        }
                    }
                    
                    stack.push(RuntimeVal::Object(obj));
                    pc += 1;
                }
                Instruction::NewMailbox { bound_specified } => {
                    let mut bound = 0; // 0 means unbounded
                    if *bound_specified {
                        if let Some(bound_val) = stack.pop() {
                            if let RuntimeVal::Logic(b) = bound_val {
                                if let Some(val) = b.to_u64() {
                                    bound = val as usize;
                                }
                            }
                        }
                    }
                    let mb = Arc::new(std::sync::Mutex::new(MailboxState::new(bound)));
                    stack.push(RuntimeVal::Mailbox(mb));
                    pc += 1;
                }
                Instruction::NewSemaphore { keys_specified } => {
                    let mut keys = 0;
                    if *keys_specified {
                        if let Some(keys_val) = stack.pop() {
                            if let RuntimeVal::Logic(b) = keys_val {
                                if let Some(val) = b.to_u64() {
                                    keys = val as usize;
                                }
                            }
                        }
                    }
                    let sem = Arc::new(std::sync::Mutex::new(SemaphoreState::new(keys)));
                    stack.push(RuntimeVal::Semaphore(sem));
                    pc += 1;
                }
                Instruction::NewArray => {
                    let mut allocated = false;
                    if let Some(size_val) = stack.pop() {
                        if let RuntimeVal::Logic(idx) = size_val {
                            if let Some(size) = idx.to_u64() {
                                let elements = vec![RuntimeVal::Logic(LogicVal::new_width(32, crate::value::State4::X)); size as usize];
                                stack.push(RuntimeVal::Array(Arc::new(std::sync::Mutex::new(elements))));
                                allocated = true;
                            }
                        }
                    }
                    if !allocated {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Cast { dest_name, dest_type } => {
                    let mut success = false;
                    if let Some(src_val) = stack.pop() {
                        match &src_val {
                            RuntimeVal::Null => {
                                let mut stored = false;
                                if let Some(this_obj) = &this_ptr {
                                    let fields = this_obj.fields.lock().unwrap();
                                    if fields.contains_key(dest_name) {
                                        drop(fields);
                                        this_obj.set_field(dest_name, RuntimeVal::Null);
                                        stored = true;
                                    }
                                }
                                if !stored {
                                    self.globals.insert(dest_name.clone(), RuntimeVal::Null);
                                }
                                success = true;
                            }
                            RuntimeVal::Object(obj) => {
                                let is_compatible_class = |vm: &VM, child: &str, parent: &str| -> bool {
                                    let mut queue = std::collections::VecDeque::new();
                                    queue.push_back(child.to_string());
                                    let mut visited = std::collections::HashSet::new();
                                    visited.insert(child.to_string());
                                    
                                    while let Some(curr) = queue.pop_front() {
                                        if curr == parent {
                                            return true;
                                        }
                                        if let Some(cls) = vm.classes.get(&curr) {
                                            if let Some(ref p) = cls.parent {
                                                if !p.is_empty() && visited.insert(p.clone()) {
                                                    queue.push_back(p.clone());
                                                }
                                            }
                                            for imp in &cls.implements_classes {
                                                if visited.insert(imp.clone()) {
                                                    queue.push_back(imp.clone());
                                                }
                                            }
                                        }
                                    }
                                    false
                                };

                                if is_compatible_class(self, &obj.class_name, dest_type) {
                                    let mut stored = false;
                                    if let Some(this_obj) = &this_ptr {
                                        let fields = this_obj.fields.lock().unwrap();
                                        if fields.contains_key(dest_name) {
                                            drop(fields);
                                            this_obj.set_field(dest_name, src_val.clone());
                                            stored = true;
                                        }
                                    }
                                    if !stored {
                                        self.globals.insert(dest_name.clone(), src_val.clone());
                                    }
                                    success = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    
                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(if success { 1 } else { 0 }, 32)));
                    pc += 1;
                }
                Instruction::CallStaticMethod { class_name, method_name, num_args } => {
                    let mut args = Vec::new();
                    for _ in 0..*num_args {
                        if let Some(arg) = stack.pop() {
                            args.push(arg);
                        }
                    }
                    args.reverse();

                    if method_name == "create" {
                        let obj = Arc::new(ClassInstance::new(class_name));
                        let mut curr_name = class_name.clone();
                        while let Some(cls) = self.classes.get(&curr_name) {
                            for var in &cls.variables {
                                let init_val = self.create_default_val(&var.data_type, var.is_associative, var.array_size);
                                obj.set_field(&var.name, init_val);
                            }
                            if let Some(ref parent) = cls.parent {
                                curr_name = parent.clone();
                            } else {
                                break;
                            }
                        }
                        stack.push(RuntimeVal::Object(obj));
                        pc += 1;
                        continue;
                    }

                    let mut curr_class_name = class_name.clone();
                    let mut method_code = None;
                    while let Some(cls) = self.classes.get(&curr_class_name) {
                        if let Some(code) = cls.methods.get(method_name) {
                            method_code = Some(Arc::clone(code));
                            break;
                        }
                        if let Some(ref parent) = cls.parent {
                            curr_class_name = parent.clone();
                        } else {
                            break;
                        }
                    }

                    if let Some(code) = method_code {
                        let child_id = self.next_pid;
                        self.next_pid += 1;
                        let mut child_proc = Process {
                            id: child_id,
                            parent_id: Some(pid),
                            instructions: code,
                            pc: 0,
                            stack: Vec::new(),
                            state: ThreadState::Ready,
                            active_children: 0,
                            this_ptr: None,
                            current_class: Some(curr_class_name),
                        };
                        for arg in args {
                            child_proc.stack.push(arg);
                        }
                        self.processes.push(child_proc);
                        self.scheduler.schedule(self.scheduler.current_time(), Region::Active, child_id);
                        active_children += 1;
                        state = ThreadState::WaitingForJoin;
                        pc += 1;
                        break;
                    } else {
                        println!("Warning: Static method '{}' not found in class '{}'.", method_name, class_name);
                        pc += 1;
                    }
                }
                Instruction::CallMethod { method_name, num_args } => {
                    if self.dpi_functions.contains_key(method_name) {
                        let mut args = Vec::new();
                        for _ in 0..*num_args {
                            if let Some(arg) = stack.pop() {
                                args.push(arg);
                            }
                        }
                        args.reverse();

                        let _target_val = stack.pop(); // pop receiver 'this'

                        let mut raw_args = Vec::new();
                        let mut c_strings = Vec::new();
                        let mut serialized_buffers = Vec::new();

                        for (arg_idx, arg) in args.iter().enumerate() {
                            match arg {
                                RuntimeVal::Logic(logic) => {
                                    raw_args.push(logic.to_u64().unwrap_or(0) as i64);
                                }
                                RuntimeVal::String(s) => {
                                    let c_str = std::ffi::CString::new(s.as_str()).unwrap();
                                    raw_args.push(c_str.as_ptr() as i64);
                                    c_strings.push(c_str);
                                }
                                RuntimeVal::Array(_) | RuntimeVal::Object(_) => {
                                    let mut buf = Vec::new();
                                    self.serialize_val(arg, &mut buf, &mut c_strings);
                                    let ptr = buf.as_mut_ptr() as i64;
                                    raw_args.push(ptr);
                                    serialized_buffers.push((arg_idx, buf));
                                }
                                _ => {
                                    raw_args.push(0);
                                }
                            }
                        }

                        while raw_args.len() < 4 {
                            raw_args.push(0);
                        }

                        let mut func_ptr = std::ptr::null_mut();
                        let c_method_name = std::ffi::CString::new(method_name.as_str()).unwrap();
                        for &lib_handle in &self.loaded_libs {
                            unsafe {
                                let ptr = dlsym(lib_handle as *mut std::os::raw::c_void, c_method_name.as_ptr());
                                if !ptr.is_null() {
                                    func_ptr = ptr;
                                    break;
                                }
                            }
                        }

                        if func_ptr.is_null() {
                            println!("Warning: DPI symbol '{}' not found in loaded libraries.", method_name);
                            stack.push(RuntimeVal::Null);
                        } else {
                            unsafe {
                                type DpiFunc = unsafe extern "C" fn(i64, i64, i64, i64) -> i64;
                                let dpi_call: DpiFunc = std::mem::transmute(func_ptr);
                                let res = dpi_call(raw_args[0], raw_args[1], raw_args[2], raw_args[3]);

                                // Deserialize modified buffers back into arguments
                                for (arg_idx, buf) in &serialized_buffers {
                                    let mut offset = 0;
                                    let mut arg_val = args[*arg_idx].clone();
                                    self.deserialize_val(buf, &mut offset, &mut arg_val);
                                }

                                let metadata = self.dpi_functions.get(method_name).unwrap();
                                if metadata.return_type == "void" {
                                    stack.push(RuntimeVal::Null);
                                } else if metadata.return_type == "string" {
                                    let c_res_ptr = res as *const std::os::raw::c_char;
                                    if !c_res_ptr.is_null() {
                                        let c_str = std::ffi::CStr::from_ptr(c_res_ptr);
                                        let s = c_str.to_string_lossy().into_owned();
                                        stack.push(RuntimeVal::String(s));
                                    } else {
                                        stack.push(RuntimeVal::String("".to_string()));
                                    }
                                } else {
                                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(res as u64, 32)));
                                }
                            }
                        }
                        pc += 1;
                        continue;
                    }

                    if method_name.starts_with('$') {
                        let mut args = Vec::new();
                        for _ in 0..*num_args {
                            if let Some(arg) = stack.pop() {
                                args.push(arg);
                            }
                        }
                        args.reverse();
                        
                        let _target_val = stack.pop();

                        if method_name == "$sformatf" {
                            if !args.is_empty() {
                                let fmt = args[0].to_string();
                                let mut formatted = fmt.clone();
                                let rest_args = &args[1..];
                                for arg in rest_args {
                                    let placeholders = ["%d", "%v", "%s", "%h", "%b", "%o", "%x"];
                                    let mut first_placeholder = None;
                                    let mut first_idx = None;
                                    for p in &placeholders {
                                        if let Some(idx) = formatted.find(p) {
                                            if first_idx.is_none() || idx < first_idx.unwrap() {
                                                first_idx = Some(idx);
                                                first_placeholder = Some(*p);
                                            }
                                        }
                                    }
                                    if let (Some(idx), _) = (first_idx, first_placeholder) {
                                        formatted.replace_range(idx..idx+2, &arg.to_string());
                                    }
                                }
                                stack.push(RuntimeVal::String(formatted));
                            } else {
                                stack.push(RuntimeVal::Null);
                            }
                        } else if method_name == "$urandom" {
                            let mut seed = self.scheduler.current_time() ^ 123456789;
                            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                            let val = (seed >> 32) as u32;
                            stack.push(RuntimeVal::Logic(LogicVal::from_u64(val as u64, 32)));
                        } else if method_name == "$urandom_range" {
                            let mut max_val = 100;
                            let mut min_val = 0;
                            if args.len() >= 1 {
                                if let Ok(val) = args[0].to_string().parse::<i64>() {
                                    max_val = val;
                                }
                            }
                            if args.len() >= 2 {
                                if let Ok(val) = args[1].to_string().parse::<i64>() {
                                    min_val = val;
                                }
                            }
                            if min_val > max_val {
                                std::mem::swap(&mut min_val, &mut max_val);
                            }
                            let range = max_val - min_val + 1;
                            let mut seed = self.scheduler.current_time() ^ 987654321;
                            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                            let offset = ((seed >> 32) as i64).abs() % range;
                            let final_val = min_val + offset;
                            stack.push(RuntimeVal::Logic(LogicVal::from_u64(final_val as u64, 32)));
                        } else {
                            stack.push(RuntimeVal::Null);
                        }
                        pc += 1;
                        continue;
                    }

                    if let Some(target_val) = stack.pop() {
                        let mut args = Vec::new();
                        for _ in 0..*num_args {
                            if let Some(arg) = stack.pop() {
                                args.push(arg);
                            }
                        }
                        args.reverse();

                        match &target_val {
                            RuntimeVal::String(s) => {
                                if method_name == "len" {
                                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(s.len() as u64, 32)));
                                } else if method_name == "atoi" {
                                    let val = s.parse::<i64>().unwrap_or(0);
                                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(val as u64, 32)));
                                } else if method_name == "compare" && !args.is_empty() {
                                    let other_str = args[0].to_string();
                                    let res = s.cmp(&other_str) as i32;
                                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(res as u64, 32)));
                                } else if method_name == "tolower" {
                                    stack.push(RuntimeVal::String(s.to_lowercase()));
                                } else if method_name == "toupper" {
                                    stack.push(RuntimeVal::String(s.to_uppercase()));
                                } else if method_name == "substr" && args.len() >= 2 {
                                    let mut start = 0;
                                    let mut end = 0;
                                    if let RuntimeVal::Logic(ref l_start) = args[0] {
                                        start = l_start.to_u64().unwrap_or(0) as usize;
                                    }
                                    if let RuntimeVal::Logic(ref l_end) = args[1] {
                                        end = l_end.to_u64().unwrap_or(0) as usize;
                                    }
                                    if start <= end && end < s.len() {
                                        stack.push(RuntimeVal::String(s[start..=end].to_string()));
                                    } else {
                                        stack.push(RuntimeVal::String("".to_string()));
                                    }
                                } else if method_name == "getc" && !args.is_empty() {
                                    let mut idx = 0;
                                    if let RuntimeVal::Logic(ref l_idx) = args[0] {
                                        idx = l_idx.to_u64().unwrap_or(0) as usize;
                                    }
                                    if idx < s.len() {
                                        let b = s.as_bytes()[idx];
                                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(b as u64, 32)));
                                    } else {
                                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
                                    }
                                } else if method_name == "putc" && args.len() >= 2 {
                                    let mut idx = 0;
                                    let mut byte_val = 0;
                                    if let RuntimeVal::Logic(ref l_idx) = args[0] {
                                        idx = l_idx.to_u64().unwrap_or(0) as usize;
                                    }
                                    if let RuntimeVal::Logic(ref l_val) = args[1] {
                                        byte_val = l_val.to_u64().unwrap_or(0) as u8;
                                    }
                                    let mut new_s = s.clone();
                                    let mut bytes = s.as_bytes().to_vec();
                                    if idx < bytes.len() {
                                        bytes[idx] = byte_val;
                                    }
                                    if let Ok(utf8_s) = String::from_utf8(bytes) {
                                        new_s = utf8_s;
                                    }
                                    
                                    let receiver_idx = pc.saturating_sub(1);
                                    if receiver_idx < instructions.len() {
                                        match &instructions[receiver_idx] {
                                            Instruction::LoadVar(var_name) => {
                                                let mut stored = false;
                                                if let Some(this_obj) = &this_ptr {
                                                    let fields = this_obj.fields.lock().unwrap();
                                                    if fields.contains_key(var_name) {
                                                        drop(fields);
                                                        this_obj.set_field(var_name, RuntimeVal::String(new_s.clone()));
                                                        stored = true;
                                                    }
                                                }
                                                if !stored {
                                                    self.globals.insert(var_name.clone(), RuntimeVal::String(new_s.clone()));
                                                }
                                            }
                                            Instruction::LoadField(field_name) => {
                                                if let Some(this_obj) = &this_ptr {
                                                    this_obj.set_field(field_name, RuntimeVal::String(new_s.clone()));
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                    stack.push(RuntimeVal::Null);
                                } else {
                                    stack.push(RuntimeVal::Null);
                                }
                                pc += 1;
                                continue;
                            }
                            RuntimeVal::Array(arr_lock) => {
                                if method_name == "size" {
                                    let arr = arr_lock.lock().unwrap();
                                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(arr.len() as u64, 32)));
                                } else if method_name == "delete" {
                                    let mut arr = arr_lock.lock().unwrap();
                                    arr.clear();
                                    stack.push(RuntimeVal::Null);
                                } else if method_name == "push_back" && !args.is_empty() {
                                    let mut arr = arr_lock.lock().unwrap();
                                    arr.push(args[0].clone());
                                    stack.push(RuntimeVal::Null);
                                } else if method_name == "push_front" && !args.is_empty() {
                                    let mut arr = arr_lock.lock().unwrap();
                                    arr.insert(0, args[0].clone());
                                    stack.push(RuntimeVal::Null);
                                } else if method_name == "pop_back" {
                                    let mut arr = arr_lock.lock().unwrap();
                                    if let Some(val) = arr.pop() {
                                        stack.push(val);
                                    } else {
                                        stack.push(RuntimeVal::Null);
                                    }
                                } else if method_name == "pop_front" {
                                    let mut arr = arr_lock.lock().unwrap();
                                    if !arr.is_empty() {
                                        let val = arr.remove(0);
                                        stack.push(val);
                                    } else {
                                        stack.push(RuntimeVal::Null);
                                    }
                                } else if method_name == "insert" && args.len() >= 2 {
                                    let mut arr = arr_lock.lock().unwrap();
                                    let mut idx_opt = None;
                                    if let RuntimeVal::Logic(idx_logic) = &args[0] {
                                        idx_opt = idx_logic.to_u64();
                                    } else if let Ok(val) = args[0].to_string().parse::<u64>() {
                                        idx_opt = Some(val);
                                    }
                                    if let Some(idx) = idx_opt {
                                        let idx = idx as usize;
                                        if idx <= arr.len() {
                                            arr.insert(idx, args[1].clone());
                                        }
                                    }
                                    stack.push(RuntimeVal::Null);
                                } else {
                                    stack.push(RuntimeVal::Null);
                                }
                                pc += 1;
                                continue;
                            }
                            RuntimeVal::AssociativeArray(map_lock) => {
                                if method_name == "size" || method_name == "num" {
                                    let map = map_lock.lock().unwrap();
                                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(map.len() as u64, 32)));
                                } else if method_name == "exists" && !args.is_empty() {
                                    let key = args[0].to_string();
                                    let map = map_lock.lock().unwrap();
                                    let exists = if map.contains_key(&key) { 1 } else { 0 };
                                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(exists, 32)));
                                } else if method_name == "delete" {
                                    let mut map = map_lock.lock().unwrap();
                                    if !args.is_empty() {
                                        let key = args[0].to_string();
                                        map.remove(&key);
                                    } else {
                                        map.clear();
                                    }
                                    stack.push(RuntimeVal::Null);
                                } else {
                                    stack.push(RuntimeVal::Null);
                                }
                                pc += 1;
                                continue;
                            }
                            RuntimeVal::Mailbox(mb_lock) => {
                                let mut mb = mb_lock.lock().unwrap();
                                if method_name == "put" && !args.is_empty() {
                                    if mb.bound > 0 && mb.queue.len() >= mb.bound {
                                        mb.put_waiters.push(pid);
                                        stack.push(target_val.clone());
                                        for arg in args.iter().rev() {
                                            stack.push(arg.clone());
                                        }
                                        state = ThreadState::WaitingOnEvent;
                                        break;
                                    } else {
                                        mb.queue.push_back(args[0].clone());
                                        let get_waiters = std::mem::take(&mut mb.get_waiters);
                                        let current_time = self.scheduler.current_time();
                                        for waiter_pid in get_waiters {
                                            if waiter_pid < self.processes.len() {
                                                self.processes[waiter_pid].state = ThreadState::Ready;
                                                self.scheduler.schedule(current_time, Region::Active, waiter_pid);
                                            }
                                        }
                                        stack.push(RuntimeVal::Null);
                                    }
                                } else if method_name == "try_put" && !args.is_empty() {
                                    if mb.bound > 0 && mb.queue.len() >= mb.bound {
                                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
                                    } else {
                                        mb.queue.push_back(args[0].clone());
                                        let get_waiters = std::mem::take(&mut mb.get_waiters);
                                        let current_time = self.scheduler.current_time();
                                        for waiter_pid in get_waiters {
                                            if waiter_pid < self.processes.len() {
                                                self.processes[waiter_pid].state = ThreadState::Ready;
                                                self.scheduler.schedule(current_time, Region::Active, waiter_pid);
                                            }
                                        }
                                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(1, 32)));
                                    }
                                } else if (method_name == "get" || method_name == "peek") && !args.is_empty() {
                                    if mb.queue.is_empty() {
                                        mb.get_waiters.push(pid);
                                        stack.push(target_val.clone());
                                        for arg in args.iter().rev() {
                                            stack.push(arg.clone());
                                        }
                                        state = ThreadState::WaitingOnEvent;
                                        break;
                                    } else {
                                        let item = if method_name == "get" {
                                            mb.queue.pop_front().unwrap()
                                        } else {
                                            mb.queue.front().unwrap().clone()
                                        };
                                        if let RuntimeVal::String(ref var_name) = args[0] {
                                            let mut stored = false;
                                            if let Some(this_obj) = &this_ptr {
                                                let fields = this_obj.fields.lock().unwrap();
                                                if fields.contains_key(var_name) {
                                                    drop(fields);
                                                    this_obj.set_field(var_name, item.clone());
                                                    stored = true;
                                                }
                                            }
                                            if !stored {
                                                self.globals.insert(var_name.clone(), item.clone());
                                            }
                                        }
                                        if method_name == "get" {
                                            let put_waiters = std::mem::take(&mut mb.put_waiters);
                                            let current_time = self.scheduler.current_time();
                                            for waiter_pid in put_waiters {
                                                if waiter_pid < self.processes.len() {
                                                    self.processes[waiter_pid].state = ThreadState::Ready;
                                                    self.scheduler.schedule(current_time, Region::Active, waiter_pid);
                                                }
                                            }
                                        }
                                        stack.push(RuntimeVal::Null);
                                    }
                                } else if (method_name == "try_get" || method_name == "try_peek") && !args.is_empty() {
                                    if mb.queue.is_empty() {
                                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
                                    } else {
                                        let item = if method_name == "try_get" {
                                            mb.queue.pop_front().unwrap()
                                        } else {
                                            mb.queue.front().unwrap().clone()
                                        };
                                        if let RuntimeVal::String(ref var_name) = args[0] {
                                            let mut stored = false;
                                            if let Some(this_obj) = &this_ptr {
                                                let fields = this_obj.fields.lock().unwrap();
                                                if fields.contains_key(var_name) {
                                                    drop(fields);
                                                    this_obj.set_field(var_name, item.clone());
                                                    stored = true;
                                                }
                                            }
                                            if !stored {
                                                self.globals.insert(var_name.clone(), item.clone());
                                            }
                                        }
                                        if method_name == "try_get" {
                                            let put_waiters = std::mem::take(&mut mb.put_waiters);
                                            let current_time = self.scheduler.current_time();
                                            for waiter_pid in put_waiters {
                                                if waiter_pid < self.processes.len() {
                                                    self.processes[waiter_pid].state = ThreadState::Ready;
                                                    self.scheduler.schedule(current_time, Region::Active, waiter_pid);
                                                }
                                            }
                                        }
                                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(1, 32)));
                                    }
                                } else if method_name == "num" {
                                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(mb.queue.len() as u64, 32)));
                                } else {
                                    stack.push(RuntimeVal::Null);
                                }
                                pc += 1;
                                continue;
                            }
                            RuntimeVal::Semaphore(sem_lock) => {
                                let mut sem = sem_lock.lock().unwrap();
                                let mut keys_val = 1;
                                if !args.is_empty() {
                                    if let RuntimeVal::Logic(b) = &args[0] {
                                        if let Some(val) = b.to_u64() {
                                            keys_val = val as usize;
                                        }
                                    }
                                }
                                if method_name == "get" {
                                    if sem.waiters.is_empty() && sem.keys >= keys_val {
                                        sem.keys -= keys_val;
                                        stack.push(RuntimeVal::Null);
                                    } else {
                                        sem.waiters.push((pid, keys_val));
                                        stack.push(target_val.clone());
                                        for arg in args.iter().rev() {
                                            stack.push(arg.clone());
                                        }
                                        state = ThreadState::WaitingOnEvent;
                                        break;
                                    }
                                } else if method_name == "try_get" {
                                    if sem.waiters.is_empty() && sem.keys >= keys_val {
                                        sem.keys -= keys_val;
                                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(1, 32)));
                                    } else {
                                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
                                    }
                                } else if method_name == "put" {
                                    sem.keys += keys_val;
                                    let current_time = self.scheduler.current_time();
                                    while !sem.waiters.is_empty() {
                                        let (waiter_pid, keys_needed) = sem.waiters[0];
                                        if sem.keys >= keys_needed {
                                            sem.waiters.remove(0);
                                            sem.keys -= keys_needed;
                                            if waiter_pid < self.processes.len() {
                                                self.processes[waiter_pid].state = ThreadState::Ready;
                                                self.scheduler.schedule(current_time, Region::Active, waiter_pid);
                                            }
                                        } else {
                                            break;
                                        }
                                    }
                                    stack.push(RuntimeVal::Null);
                                } else {
                                    stack.push(RuntimeVal::Null);
                                }
                                pc += 1;
                                continue;
                            }
                            RuntimeVal::Object(obj) => {
                                if method_name == "sample" && self.covergroups.contains_key(&obj.class_name) {
                                    let cg_name = obj.class_name.clone();
                                    let cg = self.covergroups.get(&cg_name).unwrap().clone();
                                    
                                    let mut insts = self.covergroup_instances.lock().unwrap();
                                    let cg_inst = insts.entry(cg_name.clone()).or_insert(HashMap::new());
                                    
                                    let mut cp_vals = HashMap::new();
                                    for cp in &cg.coverpoints {
                                        if let Some(val_i) = self.eval_expr(&cp.target, Some(&obj), this_ptr.as_ref()) {
                                            cp_vals.insert(cp.name.clone(), val_i);
                                            let cp_inst = cg_inst.entry(cp.name.clone()).or_insert(HashMap::new());
                                            
                                            for bin in &cp.bins {
                                                let mut matched = false;
                                                if let Some((min, max)) = bin.range {
                                                    if val_i >= min && val_i <= max {
                                                        matched = true;
                                                    }
                                                } else if let Some(v) = bin.single_val {
                                                    if val_i == v {
                                                        matched = true;
                                                    }
                                                } else {
                                                    matched = true;
                                                }
                                                
                                                if matched {
                                                    let count = cp_inst.entry(bin.name.clone()).or_insert(0);
                                                    *count += 1;
                                                    println!("VM [Coverage]: Covergroup '{}' point '{}' bin '{}' hit! Value = {}", cg_name, cp.name, bin.name, val_i);
                                                }
                                            }
                                        }
                                    }
                                    
                                    let mut cross_insts = self.cross_instances.lock().unwrap();
                                    let cg_cross = cross_insts.entry(cg_name.clone()).or_insert(HashMap::new());
                                    for cross in &cg.crosses {
                                        let cross_name = cross.join("_x_");
                                        let mut combo = Vec::new();
                                        let mut valid = true;
                                        for cp_ref in cross {
                                            if let Some(&val) = cp_vals.get(cp_ref) {
                                                combo.push(val.to_string());
                                            } else {
                                                valid = false;
                                                break;
                                            }
                                        }
                                        if valid {
                                            let combo_key = format!("({})", combo.join(", "));
                                            let cross_inst = cg_cross.entry(cross_name.clone()).or_insert(HashMap::new());
                                            let count = cross_inst.entry(combo_key.clone()).or_insert(0);
                                            *count += 1;
                                            println!("VM [Coverage]: Covergroup '{}' cross '{}' combination {} hit!", cg_name, cross_name, combo_key);
                                        }
                                    }
                                    
                                    pc += 1;
                                    continue;
                                }

                                if method_name == "randomize" {
                                    let mut curr_class_name = obj.class_name.clone();
                                    let mut rand_fields = Vec::new();
                                    let mut constraints = Vec::new();
                                    println!("VM: randomize() called on class '{}'", obj.class_name);
                                    while let Some(cls) = self.classes.get(&curr_class_name) {
                                        println!("VM:   Class '{}' variables registered: {:?}", cls.name, cls.variables);
                                        for var in &cls.variables {
                                            if var.is_rand && !*obj.all_rand_disabled.lock().unwrap() && !obj.inactive_rand_fields.lock().unwrap().contains(&var.name) {
                                                rand_fields.push(var.name.clone());
                                            }
                                        }
                                        if !*obj.all_constraints_disabled.lock().unwrap() {
                                            for c in &cls.constraints {
                                                if !obj.disabled_constraints.lock().unwrap().contains(&c.name) {
                                                    constraints.push(c.clone());
                                                }
                                            }
                                        }
                                        if let Some(ref parent) = cls.parent {
                                            curr_class_name = parent.clone();
                                        } else {
                                            break;
                                        }
                                    }

                                    let mut seed = self.scheduler.current_time() ^ 123456789;
                                    if seed == 0 { seed = 12345; }

                                    let mut solved = false;
                                    if let Some(solved_map) = self.solve_constraints_with_z3(&rand_fields, &constraints, seed) {
                                        println!("VM: Z3 Constraint Solver solved constraints successfully.");
                                        for (var_name, val) in solved_map {
                                            if rand_fields.contains(&var_name) {
                                                println!("VM:   Z3 Solver solved '{}' to {}", var_name, val);
                                                obj.set_field(&var_name, RuntimeVal::Logic(LogicVal::from_u64(val as u64, 32)));
                                            }
                                        }
                                        solved = true;
                                    }

                                    if solved {
                                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(1, 32)));
                                        pc += 1;
                                        continue;
                                    }

                                    // FALLBACK: Initialize domains for each random field
                                    let mut domains: HashMap<String, (i64, i64)> = HashMap::new();
                                    for field in &rand_fields {
                                        domains.insert(field.clone(), (0, 10000)); // Default domain [0, 10000] for testing/simulations
                                    }

                                    // Process constraints to narrow domains
                                    use sv_parser::ast::ExprNode;
                                    for constraint in &constraints {
                                        for expr in &constraint.exprs {
                                            if let ExprNode::BinaryOp { op, lhs, rhs } = expr {
                                                if let (ExprNode::Variable(ref var_name), ExprNode::Literal(ref lit_str)) = (&**lhs, &**rhs) {
                                                    if op == "inside" {
                                                        if let Some(domain) = domains.get_mut(var_name) {
                                                            let clean_str = lit_str.replace(" ", "");
                                                            if let (Some(start_idx), Some(end_idx)) = (clean_str.find('['), clean_str.find(']')) {
                                                                let range_part = &clean_str[start_idx+1..end_idx];
                                                                let parts: Vec<&str> = range_part.split(':').collect();
                                                                if parts.len() == 2 {
                                                                    if let (Ok(min_v), Ok(max_v)) = (parts[0].parse::<i64>(), parts[1].parse::<i64>()) {
                                                                        domain.0 = std::cmp::max(domain.0, min_v);
                                                                        domain.1 = std::cmp::min(domain.1, max_v);
                                                                    }
                                                                }
                                                            } else {
                                                                let parts: Vec<&str> = clean_str.split(',').collect();
                                                                if let Some(first) = parts.first() {
                                                                    if let Ok(num) = first.parse::<i64>() {
                                                                        domain.0 = std::cmp::max(domain.0, num);
                                                                        domain.1 = std::cmp::min(domain.1, num);
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    } else if let Ok(num) = lit_str.parse::<i64>() {
                                                        if let Some(domain) = domains.get_mut(var_name) {
                                                            match op.as_str() {
                                                                "<" => domain.1 = std::cmp::min(domain.1, num - 1),
                                                                "<=" => domain.1 = std::cmp::min(domain.1, num),
                                                                ">" => domain.0 = std::cmp::max(domain.0, num + 1),
                                                                ">=" => domain.0 = std::cmp::max(domain.0, num),
                                                                "==" => {
                                                                    domain.0 = std::cmp::max(domain.0, num);
                                                                    domain.1 = std::cmp::min(domain.1, num);
                                                                }
                                                                _ => {}
                                                            }
                                                        }
                                                    }
                                                } else if let (ExprNode::Literal(ref lit_str), ExprNode::Variable(ref var_name)) = (&**lhs, &**rhs) {
                                                    if let Ok(num) = lit_str.parse::<i64>() {
                                                        if let Some(domain) = domains.get_mut(var_name) {
                                                            match op.as_str() {
                                                                "<" => domain.0 = std::cmp::max(domain.0, num + 1),
                                                                "<=" => domain.0 = std::cmp::max(domain.0, num),
                                                                ">" => domain.1 = std::cmp::min(domain.1, num - 1),
                                                                ">=" => domain.1 = std::cmp::min(domain.1, num),
                                                                "==" => {
                                                                    domain.0 = std::cmp::max(domain.0, num);
                                                                    domain.1 = std::cmp::min(domain.1, num);
                                                                }
                                                                _ => {}
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    
                                    for field_name in rand_fields {
                                        let (min_val, max_val) = domains.get(&field_name).cloned().unwrap_or((0, 10000));
                                        let range = if max_val >= min_val { max_val - min_val + 1 } else { 1 };
                                        
                                        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                                        let val_offset = ((seed >> 32) as i64).abs() % range;
                                        let final_val = min_val + val_offset;
                                        
                                        println!("VM: Constraint Solver solved '{}' to {}", field_name, final_val);
                                        obj.set_field(&field_name, RuntimeVal::Logic(LogicVal::from_u64(final_val as u64, 32)));
                                    }

                                    stack.push(RuntimeVal::Logic(LogicVal::from_u64(1, 32)));
                                    pc += 1;
                                    continue;
                                }

                                let mut curr_class_name = obj.class_name.clone();
                                let mut method_code = None;
                                
                                while let Some(cls) = self.classes.get(&curr_class_name) {
                                    if let Some(code) = cls.methods.get(method_name) {
                                        method_code = Some(code.clone());
                                        break;
                                    }
                                    if let Some(ref parent) = cls.parent {
                                        curr_class_name = parent.clone();
                                    } else {
                                        break;
                                    }
                                }

                                if let Some(code) = method_code {
                                    let mut child_proc = Process {
                                        id: self.next_pid,
                                        parent_id: Some(pid),
                                        instructions: code,
                                        pc: 0,
                                        stack: Vec::new(),
                                        state: ThreadState::Ready,
                                        active_children: 0,
                                        this_ptr: Some(Arc::clone(&obj)),
                                        current_class: Some(curr_class_name),
                                    };
                                    self.next_pid += 1;
                                    let child_id = child_proc.id;
                                    
                                    for arg in args {
                                        child_proc.stack.push(arg);
                                    }
                                    
                                    self.processes.push(child_proc);
                                    self.scheduler.schedule(self.scheduler.current_time(), Region::Active, child_id);
                                    
                                    active_children += 1;
                                    state = ThreadState::WaitingForJoin;
                                    pc += 1;
                                    break;
                                } else {
                                    println!("Warning: Method '{}' not found in class '{}'.", method_name, obj.class_name);
                                    pc += 1;
                                }
                            }
                            _ => {
                                println!("Warning: Attempted to call method '{}' on non-object target.", method_name);
                                pc += 1;
                            }
                        }
                    } else {
                        println!("Warning: Attempted to call method '{}' on null object.", method_name);
                        pc += 1;
                    }
                }
                Instruction::CallSuperMethod { method_name, num_args } => {
                    if let Some(RuntimeVal::Object(obj)) = stack.pop() {
                        let mut args = Vec::new();
                        for _ in 0..*num_args {
                            if let Some(arg) = stack.pop() {
                                args.push(arg);
                            }
                        }
                        args.reverse();

                        let caller_class = self.processes[pid].current_class.clone();
                        let start_class_name = if let Some(cls_name) = caller_class {
                            if let Some(cls) = self.classes.get(&cls_name) {
                                cls.parent.clone()
                            } else {
                                None
                            }
                        } else {
                            None
                        };

                        if let Some(ref start_class) = start_class_name {
                            let mut curr_class_name = start_class.clone();
                            let mut method_code = None;
                            
                            while let Some(cls) = self.classes.get(&curr_class_name) {
                                if let Some(code) = cls.methods.get(method_name) {
                                    method_code = Some(Arc::clone(code));
                                    break;
                                }
                                if let Some(ref parent) = cls.parent {
                                    curr_class_name = parent.clone();
                                } else {
                                    break;
                                }
                            }

                            if let Some(code) = method_code {
                                let child_id = self.next_pid;
                                self.next_pid += 1;
                                
                                let mut child_proc = Process {
                                    id: child_id,
                                    parent_id: Some(pid),
                                    instructions: code,
                                    pc: 0,
                                    stack: Vec::new(),
                                    state: ThreadState::Ready,
                                    active_children: 0,
                                    this_ptr: Some(Arc::clone(&obj)),
                                    current_class: Some(curr_class_name),
                                };
                                
                                for arg in args {
                                    child_proc.stack.push(arg);
                                }
                                
                                self.processes.push(child_proc);
                                self.scheduler.schedule(self.scheduler.current_time(), Region::Active, child_id);
                                
                                active_children += 1;
                                state = ThreadState::WaitingForJoin;
                                pc += 1;
                                break;
                            } else {
                                println!("Warning: Super method '{}' not found starting from class '{}'.", method_name, start_class);
                                pc += 1;
                            }
                        } else {
                            println!("Warning: Attempted to call super method '{}' but no superclass exists.", method_name);
                            pc += 1;
                        }
                    } else {
                        println!("Warning: Attempted to call super method '{}' on null object.", method_name);
                        pc += 1;
                    }
                }
                Instruction::RunTest => {
                    if let Some(RuntimeVal::String(test_name)) = stack.pop() {
                        println!("[{:4} ns] UVM run_test(\"{}\") triggered!", self.scheduler.current_time(), test_name);
                        
                        let test_obj = Arc::new(ClassInstance::new(&test_name));
                        let mut curr_name = test_name.clone();
                        while let Some(cls) = self.classes.get(&curr_name) {
                            for var in &cls.variables {
                                let init_val = self.create_default_val(&var.data_type, var.is_associative, var.array_size);
                                test_obj.set_field(&var.name, init_val);
                            }
                            if let Some(ref parent) = cls.parent {
                                curr_name = parent.clone();
                            } else {
                                break;
                            }
                        }
                        
                        self.globals.insert("uvm_test_top".to_string(), RuntimeVal::Object(Arc::clone(&test_obj)));
                        
                        let mut has_run = false;
                        let mut curr_name = test_name.clone();
                        while let Some(cls) = self.classes.get(&curr_name) {
                            if cls.methods.contains_key("run_phase") {
                                has_run = true;
                                break;
                            }
                            if let Some(ref parent) = cls.parent {
                                curr_name = parent.clone();
                            } else {
                                break;
                            }
                        }

                        let mut has_report = false;
                        let mut curr_name = test_name.clone();
                        while let Some(cls) = self.classes.get(&curr_name) {
                            if cls.methods.contains_key("report_phase") {
                                has_report = true;
                                break;
                            }
                            if let Some(ref parent) = cls.parent {
                                curr_name = parent.clone();
                            } else {
                                break;
                            }
                        }

                        let mut uvm_runner_code = vec![
                            Instruction::LoadVar("uvm_test_top".to_string()),
                            Instruction::CallMethod { method_name: "build_phase".to_string(), num_args: 0 },
                        ];
                        if has_run {
                            uvm_runner_code.push(Instruction::LoadVar("uvm_test_top".to_string()));
                            uvm_runner_code.push(Instruction::CallMethod { method_name: "run_phase".to_string(), num_args: 0 });
                        }
                        if has_report {
                            uvm_runner_code.push(Instruction::LoadVar("uvm_test_top".to_string()));
                            uvm_runner_code.push(Instruction::CallMethod { method_name: "report_phase".to_string(), num_args: 0 });
                        }
                        uvm_runner_code.push(Instruction::Halt);

                        let child_id = self.next_pid;
                        self.next_pid += 1;
                        
                        let child_proc = Process {
                            id: child_id,
                            parent_id: Some(pid),
                            instructions: Arc::new(uvm_runner_code),
                            pc: 0,
                            stack: Vec::new(),
                            state: ThreadState::Ready,
                            active_children: 0,
                            this_ptr: None,
                            current_class: None,
                        };
                        self.processes.push(child_proc);
                        self.scheduler.schedule(self.scheduler.current_time(), Region::Active, child_id);
                        
                        active_children += 1;
                        state = ThreadState::WaitingForJoin;
                    }
                    pc += 1;
                    break;
                }
                Instruction::TriggerEvent(name) => {
                    let mut event_opt = None;
                    if let Some(this_obj) = &this_ptr {
                        if let Some(RuntimeVal::Event(state)) = this_obj.get_field(name) {
                            event_opt = Some(state);
                        }
                    }
                    if event_opt.is_none() {
                        if let Some(RuntimeVal::Event(state)) = self.globals.get(name).cloned() {
                            event_opt = Some(state);
                        } else {
                            let new_event = Arc::new(std::sync::Mutex::new(EventState::new()));
                            self.globals.insert(name.clone(), RuntimeVal::Event(Arc::clone(&new_event)));
                            event_opt = Some(new_event);
                        }
                    }

                    if let Some(event_state_mutex) = event_opt {
                        let mut state_guard = event_state_mutex.lock().unwrap();
                        let waiters = std::mem::take(&mut state_guard.waiters);
                        let current_time = self.scheduler.current_time();
                        for waiter_pid in waiters {
                            if waiter_pid < self.processes.len() {
                                self.processes[waiter_pid].state = ThreadState::Ready;
                                self.scheduler.schedule(current_time, Region::Active, waiter_pid);
                            }
                        }
                    }
                    pc += 1;
                }
                Instruction::WaitEvent(name) => {
                    let mut event_opt = None;
                    if let Some(this_obj) = &this_ptr {
                        if let Some(RuntimeVal::Event(state)) = this_obj.get_field(name) {
                            event_opt = Some(state);
                        }
                    }
                    if event_opt.is_none() {
                        if let Some(RuntimeVal::Event(state)) = self.globals.get(name).cloned() {
                            event_opt = Some(state);
                        } else {
                            let new_event = Arc::new(std::sync::Mutex::new(EventState::new()));
                            self.globals.insert(name.clone(), RuntimeVal::Event(Arc::clone(&new_event)));
                            event_opt = Some(new_event);
                        }
                    }

                    if let Some(event_state_mutex) = event_opt {
                        let mut state_guard = event_state_mutex.lock().unwrap();
                        state_guard.waiters.push(pid);
                        state = ThreadState::WaitingOnEvent;
                        pc += 1;
                        break;
                    } else {
                        pc += 1;
                    }
                }
                Instruction::Add => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_u = a.to_u64().unwrap_or(0);
                        let b_u = b.to_u64().unwrap_or(0);
                        let width = std::cmp::max(a.bits.len(), b.bits.len());
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(a_u + b_u, width)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Sub => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_u = a.to_u64().unwrap_or(0);
                        let b_u = b.to_u64().unwrap_or(0);
                        let width = std::cmp::max(a.bits.len(), b.bits.len());
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(a_u.wrapping_sub(b_u), width)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Mul => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_u = a.to_u64().unwrap_or(0);
                        let b_u = b.to_u64().unwrap_or(0);
                        let width = std::cmp::max(a.bits.len(), b.bits.len());
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(a_u.wrapping_mul(b_u), width)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Div => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_u = a.to_u64().unwrap_or(0);
                        let b_u = b.to_u64().unwrap_or(0);
                        let width = std::cmp::max(a.bits.len(), b.bits.len());
                        let res = if b_u != 0 { a_u / b_u } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, width)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Mod => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_u = a.to_u64().unwrap_or(0);
                        let b_u = b.to_u64().unwrap_or(0);
                        let width = std::cmp::max(a.bits.len(), b.bits.len());
                        let res = if b_u != 0 { a_u % b_u } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, width)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Shl => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_u = a.to_u64().unwrap_or(0);
                        let b_u = b.to_u64().unwrap_or(0);
                        let res = if b_u < 64 { a_u << b_u } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, a.bits.len())));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Shr => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_u = a.to_u64().unwrap_or(0);
                        let b_u = b.to_u64().unwrap_or(0);
                        let res = if b_u < 64 { a_u >> b_u } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, a.bits.len())));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Xor => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        stack.push(RuntimeVal::Logic(a.bitwise_xor(&b)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::LogicalAnd => {
                    if let (Some(b), Some(a)) = (stack.pop(), stack.pop()) {
                        let res = if a.is_true() && b.is_true() { 1 } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, 1)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::LogicalOr => {
                    if let (Some(b), Some(a)) = (stack.pop(), stack.pop()) {
                        let res = if a.is_true() || b.is_true() { 1 } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, 1)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::LogicalNot => {
                    if let Some(a) = stack.pop() {
                        let res = if !a.is_true() { 1 } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, 1)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Neg => {
                    if let Some(RuntimeVal::Logic(a)) = stack.pop() {
                        let a_u = a.to_u64().unwrap_or(0);
                        let res = 0u64.wrapping_sub(a_u);
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, a.bits.len())));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::BranchIfTrue(target) => {
                    if let Some(val) = stack.pop() {
                        if val.is_true() {
                            pc = *target;
                        } else {
                            pc += 1;
                        }
                    } else {
                        pc += 1;
                    }
                }
                Instruction::LoadElement => {
                    if let (Some(index_val), Some(array_val)) = (stack.pop(), stack.pop()) {
                        let mut loaded = false;
                        match array_val {
                            RuntimeVal::Array(vec_mutex) => {
                                if let RuntimeVal::Logic(idx) = index_val {
                                    if let Some(i) = idx.to_u64() {
                                        let elements = vec_mutex.lock().unwrap();
                                        if (i as usize) < elements.len() {
                                            stack.push(elements[i as usize].clone());
                                            loaded = true;
                                        }
                                    }
                                }
                            }
                            RuntimeVal::AssociativeArray(map_mutex) => {
                                let key = index_val.to_string();
                                let map = map_mutex.lock().unwrap();
                                if let Some(val) = map.get(&key) {
                                    stack.push(val.clone());
                                    loaded = true;
                                }
                            }
                            _ => {}
                        }
                        if !loaded {
                            stack.push(RuntimeVal::Null);
                        }
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::StoreElement => {
                    if let (Some(index_val), Some(array_val), Some(value)) = (stack.pop(), stack.pop(), stack.pop()) {
                        match array_val {
                            RuntimeVal::Array(vec_mutex) => {
                                if let RuntimeVal::Logic(idx) = index_val {
                                    if let Some(i) = idx.to_u64() {
                                        let mut elements = vec_mutex.lock().unwrap();
                                        if (i as usize) < elements.len() {
                                            elements[i as usize] = value;
                                        }
                                    }
                                }
                            }
                            RuntimeVal::AssociativeArray(map_mutex) => {
                                let key = index_val.to_string();
                                let mut map = map_mutex.lock().unwrap();
                                map.insert(key, value);
                            }
                            _ => {}
                        }
                    }
                    pc += 1;
                }
                Instruction::Randomize { inline_constraints } => {
                    if let Some(RuntimeVal::Object(obj)) = stack.pop() {
                        let mut curr_class_name = obj.class_name.clone();
                        let mut rand_fields = Vec::new();
                        let mut constraints = Vec::new();
                        println!("VM: Instruction::Randomize called on class '{}'", obj.class_name);
                        while let Some(cls) = self.classes.get(&curr_class_name) {
                            println!("VM:   Class '{}' variables registered: {:?}", cls.name, cls.variables);
                            for var in &cls.variables {
                                if var.is_rand && !*obj.all_rand_disabled.lock().unwrap() && !obj.inactive_rand_fields.lock().unwrap().contains(&var.name) {
                                    rand_fields.push(var.name.clone());
                                }
                            }
                            if !*obj.all_constraints_disabled.lock().unwrap() {
                                for c in &cls.constraints {
                                    if !obj.disabled_constraints.lock().unwrap().contains(&c.name) {
                                        constraints.push(c.clone());
                                    }
                                }
                            }
                            if let Some(ref parent) = cls.parent {
                                curr_class_name = parent.clone();
                            } else {
                                break;
                            }
                        }

                        // Merge inline constraints!
                        if !inline_constraints.is_empty() {
                            constraints.push(ConstraintNode {
                                name: "inline".to_string(),
                                exprs: inline_constraints.clone(),
                            });
                        }

                        let mut seed = self.scheduler.current_time() ^ 123456789;
                        if seed == 0 { seed = 12345; }

                        let mut solved = false;
                        if let Some(solved_map) = self.solve_constraints_with_z3(&rand_fields, &constraints, seed) {
                            println!("VM: Z3 Constraint Solver solved constraints successfully.");
                            for (var_name, val) in solved_map {
                                if rand_fields.contains(&var_name) {
                                    println!("VM:   Z3 Solver solved '{}' to {}", var_name, val);
                                    obj.set_field(&var_name, RuntimeVal::Logic(LogicVal::from_u64(val as u64, 32)));
                                }
                            }
                            solved = true;
                        }

                        if solved {
                            stack.push(RuntimeVal::Logic(LogicVal::from_u64(1, 32)));
                        } else {
                            // FALLBACK: Initialize domains for each random field
                            let mut domains: HashMap<String, (i64, i64)> = HashMap::new();
                            for field in &rand_fields {
                                domains.insert(field.clone(), (0, 10000));
                            }

                            // Process constraints to narrow domains
                            use sv_parser::ast::ExprNode;
                            for constraint in &constraints {
                                for expr in &constraint.exprs {
                                    if let ExprNode::BinaryOp { op, lhs, rhs } = expr {
                                        if let (ExprNode::Variable(ref var_name), ExprNode::Literal(ref lit_str)) = (&**lhs, &**rhs) {
                                            if op == "inside" {
                                                if let Some(domain) = domains.get_mut(var_name) {
                                                    let clean_str = lit_str.replace(" ", "");
                                                    let clean_str = clean_str.replace("[", "").replace("]", "");
                                                    let parts: Vec<&str> = clean_str.split(':').collect();
                                                    if parts.len() == 2 {
                                                        let min = parts[0].parse::<i64>().unwrap_or(0);
                                                        let max = parts[1].parse::<i64>().unwrap_or(10000);
                                                        *domain = (min, max);
                                                        println!("VM [Fallback Solver]: Narrowed domain of '{}' to [{:?}]", var_name, domain);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            let mut rng_seed = seed;
                            for field in &rand_fields {
                                let domain = domains.get(field).cloned().unwrap_or((0, 10000));
                                rng_seed = rng_seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                                let range = domain.1 - domain.0 + 1;
                                let val = if range > 0 {
                                    domain.0 + (((rng_seed >> 32) as i64).abs() % range)
                                } else {
                                    domain.0
                                };
                                println!("VM [Fallback Solver]: Assigned '{}' to {}", field, val);
                                obj.set_field(field, RuntimeVal::Logic(LogicVal::from_u64(val as u64, 32)));
                            }
                            stack.push(RuntimeVal::Logic(LogicVal::from_u64(1, 32)));
                        }
                    } else {
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
                    }
                    pc += 1;
                }
                Instruction::ConstraintMode { target_specified } => {
                    let mut active = true;
                    if *target_specified {
                        if let (Some(bit_val), Some(c_name_val), Some(obj_val)) = (stack.pop(), stack.pop(), stack.pop()) {
                            if let RuntimeVal::Logic(b) = bit_val {
                                if let Some(val) = b.to_u64() {
                                    active = val != 0;
                                }
                            }
                            let c_name = c_name_val.to_string();
                            if let RuntimeVal::Object(obj) = obj_val {
                                if active {
                                    obj.disabled_constraints.lock().unwrap().remove(&c_name);
                                } else {
                                    obj.disabled_constraints.lock().unwrap().insert(c_name);
                                }
                            }
                        }
                    } else {
                        if let (Some(bit_val), Some(obj_val)) = (stack.pop(), stack.pop()) {
                            if let RuntimeVal::Logic(b) = bit_val {
                                if let Some(val) = b.to_u64() {
                                    active = val != 0;
                                }
                            }
                            if let RuntimeVal::Object(obj) = obj_val {
                                *obj.all_constraints_disabled.lock().unwrap() = !active;
                            }
                        }
                    }
                    stack.push(RuntimeVal::Null);
                    pc += 1;
                }
                Instruction::RandMode { target_specified } => {
                    let mut active = true;
                    if *target_specified {
                        if let (Some(bit_val), Some(v_name_val), Some(obj_val)) = (stack.pop(), stack.pop(), stack.pop()) {
                            if let RuntimeVal::Logic(b) = bit_val {
                                if let Some(val) = b.to_u64() {
                                    active = val != 0;
                                }
                            }
                            let v_name = v_name_val.to_string();
                            if let RuntimeVal::Object(obj) = obj_val {
                                if active {
                                    obj.inactive_rand_fields.lock().unwrap().remove(&v_name);
                                } else {
                                    obj.inactive_rand_fields.lock().unwrap().insert(v_name);
                                }
                            }
                        }
                    } else {
                        if let (Some(bit_val), Some(obj_val)) = (stack.pop(), stack.pop()) {
                            if let RuntimeVal::Logic(b) = bit_val {
                                if let Some(val) = b.to_u64() {
                                    active = val != 0;
                                }
                            }
                            if let RuntimeVal::Object(obj) = obj_val {
                                *obj.all_rand_disabled.lock().unwrap() = !active;
                            }
                        }
                    }
                    stack.push(RuntimeVal::Null);
                    pc += 1;
                }
                Instruction::And => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        stack.push(RuntimeVal::Logic(a.bitwise_and(&b)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Or => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        stack.push(RuntimeVal::Logic(a.bitwise_or(&b)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Not => {
                    if let Some(RuntimeVal::Logic(a)) = stack.pop() {
                        stack.push(RuntimeVal::Logic(a.bitwise_not()));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Equal => {
                    if let (Some(b), Some(a)) = (stack.pop(), stack.pop()) {
                        let res = if a.equal_to(&b) { 1 } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, 1)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::NotEqual => {
                    if let (Some(b), Some(a)) = (stack.pop(), stack.pop()) {
                        let res = if !a.equal_to(&b) { 1 } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, 1)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::LessThan => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_val = a.to_u64().unwrap_or(0);
                        let b_val = b.to_u64().unwrap_or(0);
                        let res = if a_val < b_val { 1 } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, 1)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::LessThanOrEqual => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_val = a.to_u64().unwrap_or(0);
                        let b_val = b.to_u64().unwrap_or(0);
                        let res = if a_val <= b_val { 1 } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, 1)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::GreaterThan => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_val = a.to_u64().unwrap_or(0);
                        let b_val = b.to_u64().unwrap_or(0);
                        let res = if a_val > b_val { 1 } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, 1)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::GreaterThanOrEqual => {
                    if let (Some(RuntimeVal::Logic(b)), Some(RuntimeVal::Logic(a))) = (stack.pop(), stack.pop()) {
                        let a_val = a.to_u64().unwrap_or(0);
                        let b_val = b.to_u64().unwrap_or(0);
                        let res = if a_val >= b_val { 1 } else { 0 };
                        stack.push(RuntimeVal::Logic(LogicVal::from_u64(res, 1)));
                    } else {
                        stack.push(RuntimeVal::Null);
                    }
                    pc += 1;
                }
                Instruction::Jump(target) => {
                    pc = *target;
                }
                Instruction::BranchIfFalse(target) => {
                    if let Some(val) = stack.pop() {
                        if !val.is_true() {
                            pc = *target;
                        } else {
                            pc += 1;
                        }
                    } else {
                        pc += 1;
                    }
                }
                Instruction::Delay(amt) => {
                    let wake_time = self.scheduler.current_time() + *amt;
                    state = ThreadState::Delayed(wake_time);
                    self.scheduler.schedule(wake_time, Region::Active, pid);
                    pc += 1;
                    break;
                }
                Instruction::ClockDelay(count) => {
                    self.clk_waiters.push((pid, *count));
                    state = ThreadState::WaitingOnEvent;
                    pc += 1;
                    break;
                }
                Instruction::Fork(targets) => {
                    let parent_id = pid;
                    let num_children = targets.len();
                    active_children += num_children;
                    
                    for &target in targets {
                        let child_id = self.next_pid;
                        self.next_pid += 1;
                        
                        let child_proc = Process {
                            id: child_id,
                            parent_id: Some(parent_id),
                            instructions: Arc::clone(&instructions),
                            pc: target,
                            stack: Vec::new(),
                            state: ThreadState::Ready,
                            active_children: 0,
                            this_ptr: this_ptr.clone(),
                            current_class: current_class.clone(),
                        };
                        self.processes.push(child_proc);
                        self.scheduler.schedule(self.scheduler.current_time(), Region::Active, child_id);
                    }
                    state = ThreadState::WaitingForJoin;
                    pc += 1;
                    break;
                }
                Instruction::Join => {
                    if active_children > 0 {
                        state = ThreadState::WaitingForJoin;
                        break;
                    } else {
                        pc += 1;
                    }
                }
                Instruction::Display(fmt) => {
                    let num_placeholders = fmt.matches("%d").count()
                        + fmt.matches("%v").count()
                        + fmt.matches("%s").count()
                        + fmt.matches("%h").count()
                        + fmt.matches("%b").count()
                        + fmt.matches("%o").count()
                        + fmt.matches("%x").count();
                    let mut args = Vec::new();
                    for _ in 0..num_placeholders {
                        if let Some(val) = stack.pop() {
                            args.push(val);
                        }
                    }
                    args.reverse();
                    
                    let mut output = fmt.clone();
                    for val in args {
                        let placeholders = ["%d", "%v", "%s", "%h", "%b", "%o", "%x"];
                        let mut first_placeholder = None;
                        let mut first_idx = None;
                        for p in &placeholders {
                            if let Some(idx) = output.find(p) {
                                if first_idx.is_none() || idx < first_idx.unwrap() {
                                    first_idx = Some(idx);
                                    first_placeholder = Some(*p);
                                }
                            }
                        }
                        if let (Some(idx), Some(p)) = (first_idx, first_placeholder) {
                            let formatted = match &val {
                                RuntimeVal::Logic(logic_val) => {
                                    if let Some(num) = logic_val.to_u64() {
                                        match p {
                                            "%d" => num.to_string(),
                                            "%h" | "%x" => format!("{:x}", num),
                                            "%o" => format!("{:o}", num),
                                            "%b" => {
                                                let mut s = String::new();
                                                for b in &logic_val.bits {
                                                    s.push(b.to_char());
                                                }
                                                s
                                            }
                                            _ => val.to_string(),
                                        }
                                    } else {
                                        val.to_string()
                                    }
                                }
                                RuntimeVal::String(s) => s.clone(),
                                _ => val.to_string(),
                            };
                            output.replace_range(idx..idx+2, &formatted);
                        }
                    }
                    println!("[{:4} ns] {}", self.scheduler.current_time(), output);
                    pc += 1;
                }
                Instruction::StoreVarNonBlocking(name) => {
                    // Non-blocking assignment: queue the update for the NBA region.
                    // The RHS value has already been evaluated and is on the stack.
                    if let Some(val) = stack.pop() {
                        self.nba_updates.push(NbaUpdate::Var {
                            this_ptr: this_ptr.clone(),
                            name: name.clone(),
                            val,
                        });
                        // Schedule a dummy NBA event to ensure the scheduler
                        // enters the NBA region for this time slot.
                        if !self.scheduler.has_nba_pending() {
                            self.scheduler.schedule_nba(usize::MAX);
                        }
                    }
                    pc += 1;
                }
                Instruction::StoreFieldNonBlocking(name) => {
                    if let (Some(RuntimeVal::Object(obj)), Some(val)) = (stack.pop(), stack.pop()) {
                        self.nba_updates.push(NbaUpdate::Field {
                            obj,
                            name: name.clone(),
                            val,
                        });
                        if !self.scheduler.has_nba_pending() {
                            self.scheduler.schedule_nba(usize::MAX);
                        }
                    }
                    pc += 1;
                }
                Instruction::StoreElementNonBlocking => {
                    if stack.len() >= 3 {
                        let index = stack.pop().unwrap();
                        let array = stack.pop().unwrap();
                        let val = stack.pop().unwrap();
                        self.nba_updates.push(NbaUpdate::Element {
                            array,
                            index,
                            val,
                        });
                        if !self.scheduler.has_nba_pending() {
                            self.scheduler.schedule_nba(usize::MAX);
                        }
                    }
                    pc += 1;
                }
                Instruction::DumpFile => {
                    if let Some(RuntimeVal::String(filename)) = stack.pop() {
                        self.vcd_file_path = Some(filename);
                    }
                    pc += 1;
                }
                Instruction::DumpVars => {
                    self.vcd_enabled = true;
                    let current_time = self.scheduler.current_time();
                    for (name, val) in &self.globals {
                        self.vcd_changes.push((current_time, name.clone(), val.clone()));
                        if let RuntimeVal::Object(obj) = val {
                            let fields = obj.fields.lock().unwrap();
                            for (fname, fval) in fields.iter() {
                                self.vcd_changes.push((
                                    current_time,
                                    format!("{}.{}", name, fname),
                                    fval.clone(),
                                ));
                            }
                        }
                    }
                    pc += 1;
                }
                Instruction::RegisterAssign { lhs, rhs_expr } => {
                    self.register_continuous_assign(lhs.clone(), rhs_expr.clone());
                    pc += 1;
                }
                Instruction::AssertProperty { clock, cond_expr, success_insts, fail_insts } => {
                    self.register_assert_property(clock.clone(), cond_expr.clone(), success_insts.clone(), fail_insts.clone());
                    pc += 1;
                }
                Instruction::Halt => {
                    state = ThreadState::Terminated;
                    break;
                }
            }
        }

        let proc = &mut self.processes[pid];
        proc.pc = pc;
        proc.stack = stack;
        proc.state = state;
        proc.active_children = active_children;

        if state == ThreadState::Terminated {
            if let Some(parent_id) = proc.parent_id {
                let parent = &mut self.processes[parent_id];
                parent.active_children = parent.active_children.saturating_sub(1);
                if parent.active_children == 0 && parent.state == ThreadState::WaitingForJoin {
                    parent.state = ThreadState::Ready;
                    self.scheduler.schedule(self.scheduler.current_time(), Region::Active, parent_id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fork_join_with_delays() {
        let mut vm = VM::new();

        let insts = vec![
            /* 0 */ Instruction::Display("Parent starting".to_string()),
            /* 1 */ Instruction::Fork(vec![8, 13]),
            /* 2 */ Instruction::Join,
            /* 3 */ Instruction::Display("Parent finished after join".to_string()),
            /* 4 */ Instruction::Halt,
            
            /* 5 */ Instruction::Halt,
            /* 6 */ Instruction::Halt,
            /* 7 */ Instruction::Halt,

            // Thread 1
            /* 8 */ Instruction::Display("Child 1 starting".to_string()),
            /* 9 */ Instruction::Delay(10),
            /* 10 */ Instruction::Display("Child 1 finished after delay".to_string()),
            /* 11 */ Instruction::Halt,
            
            /* 12 */ Instruction::Halt,

            // Thread 2
            /* 13 */ Instruction::Display("Child 2 starting".to_string()),
            /* 14 */ Instruction::Delay(25),
            /* 15 */ Instruction::Display("Child 2 finished after delay".to_string()),
            /* 16 */ Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        assert_eq!(vm.scheduler.current_time(), 25);
    }

    #[test]
    fn test_event_trigger_and_wait() {
        let mut vm = VM::new();

        let insts = vec![
            /* 0 */ Instruction::Fork(vec![5, 9]),
            /* 1 */ Instruction::Join,
            /* 2 */ Instruction::Halt,
            /* 3 */ Instruction::Halt,
            /* 4 */ Instruction::Halt,

            // Thread 1: Wait on event "my_event", then delay 10
            /* 5 */ Instruction::WaitEvent("my_event".to_string()),
            /* 6 */ Instruction::Delay(10),
            /* 7 */ Instruction::Halt,
            /* 8 */ Instruction::Halt,

            // Thread 2: Delay 15, then trigger event "my_event"
            /* 9 */ Instruction::Delay(15),
            /* 10 */ Instruction::TriggerEvent("my_event".to_string()),
            /* 11 */ Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // Thread 2 finishes triggering at time 15.
        // Thread 1 gets woken up at 15, then delays 10, so finishes at 25.
        assert_eq!(vm.scheduler.current_time(), 25);
    }

    #[test]
    fn test_oop_field_access() {
        let mut vm = VM::new();

        // Register class Packet with fields id and data
        vm.register_class(
            "Packet",
            None,
            vec![
                VariableNode { name: "id".to_string(), data_type: "int".to_string(), is_rand: false, array_size: None, is_associative: false },
                VariableNode { name: "data".to_string(), data_type: "int".to_string(), is_rand: false, array_size: None, is_associative: false },
            ],
            HashMap::new(),
            Vec::new(),
            false,
        );

        let insts = vec![
            // pkt = new;
            Instruction::NewObject("Packet".to_string()),
            Instruction::StoreVar("pkt".to_string()),

            // pkt.id = 42;
            Instruction::PushLogic(LogicVal::from_u64(42, 32)),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::StoreField("id".to_string()),

            // pkt.data = 123;
            Instruction::PushLogic(LogicVal::from_u64(123, 32)),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::StoreField("data".to_string()),

            // read pkt.id + pkt.data
            Instruction::LoadVar("pkt".to_string()),
            Instruction::LoadField("id".to_string()),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::LoadField("data".to_string()),
            Instruction::Add,
            Instruction::StoreVar("res".to_string()),
            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        let final_res = vm.globals.get("res").cloned().unwrap();
        match final_res {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 165); // 42 + 123 = 165
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_new_features_execution() {
        let mut vm = VM::new();

        vm.register_class(
            "Container",
            None,
            vec![
                VariableNode { name: "arr".to_string(), data_type: "int".to_string(), is_rand: false, array_size: Some(5), is_associative: false },
            ],
            HashMap::new(),
            Vec::new(),
            false,
        );

        let insts = vec![
            Instruction::NewObject("Container".to_string()),
            Instruction::StoreVar("c".to_string()),

            Instruction::PushLogic(LogicVal::from_u64(42, 32)),
            Instruction::LoadVar("c".to_string()),
            Instruction::LoadField("arr".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(2, 32)),
            Instruction::StoreElement,

            Instruction::LoadVar("c".to_string()),
            Instruction::LoadField("arr".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(2, 32)),
            Instruction::LoadElement,
            Instruction::StoreVar("res".to_string()),
            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        let final_res = vm.globals.get("res").cloned().unwrap();
        match final_res {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 42);
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_super_method_call() {
        let mut vm = VM::new();

        // Register class Base
        vm.register_class(
            "Base",
            None,
            vec![
                VariableNode { name: "val".to_string(), data_type: "int".to_string(), is_rand: false, array_size: None, is_associative: false },
            ],
            {
                let mut methods = HashMap::new();
                methods.insert(
                    "init_val".to_string(),
                    vec![
                        Instruction::PushLogic(LogicVal::from_u64(10, 32)),
                        Instruction::LoadVar("this".to_string()),
                        Instruction::StoreField("val".to_string()),
                        Instruction::Halt,
                    ],
                );
                methods
            },
            Vec::new(),
            false,
        );

        // Register class Derived extending Base
        vm.register_class(
            "Derived",
            Some("Base".to_string()),
            vec![
                VariableNode { name: "val".to_string(), data_type: "int".to_string(), is_rand: false, array_size: None, is_associative: false },
            ],
            {
                let mut methods = HashMap::new();
                methods.insert(
                    "init_val".to_string(),
                    vec![
                        Instruction::LoadVar("super".to_string()),
                        Instruction::CallSuperMethod { method_name: "init_val".to_string(), num_args: 0 },
                        Instruction::LoadVar("this".to_string()),
                        Instruction::LoadField("val".to_string()),
                        Instruction::PushLogic(LogicVal::from_u64(5, 32)),
                        Instruction::Add,
                        Instruction::LoadVar("this".to_string()),
                        Instruction::StoreField("val".to_string()),
                        Instruction::Halt,
                    ],
                );
                methods
            },
            Vec::new(),
            false,
        );

        let insts = vec![
            Instruction::NewObject("Derived".to_string()),
            Instruction::StoreVar("d".to_string()),

            Instruction::LoadVar("d".to_string()),
            Instruction::CallMethod { method_name: "init_val".to_string(), num_args: 0 },

            Instruction::LoadVar("d".to_string()),
            Instruction::LoadField("val".to_string()),
            Instruction::StoreVar("res".to_string()),
            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        let final_res = vm.globals.get("res").cloned().unwrap();
        match final_res {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 15);
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_cast_dynamic() {
        let mut vm = VM::new();

        // Register class Base
        vm.register_class(
            "Base",
            None,
            vec![],
            HashMap::new(),
            Vec::new(),
            false,
        );

        // Register class Derived extending Base
        vm.register_class(
            "Derived",
            Some("Base".to_string()),
            vec![],
            HashMap::new(),
            Vec::new(),
            false,
        );

        // Register class Unrelated
        vm.register_class(
            "Unrelated",
            None,
            vec![],
            HashMap::new(),
            Vec::new(),
            false,
        );

        let insts = vec![
            // d = new Derived;
            Instruction::NewObject("Derived".to_string()),
            Instruction::StoreVar("d".to_string()),

            // Cast d to Base (dest_name: "b", dest_type: "Base")
            Instruction::LoadVar("d".to_string()),
            Instruction::Cast { dest_name: "b".to_string(), dest_type: "Base".to_string() },
            Instruction::StoreVar("cast_base_res".to_string()),

            // Cast d to Unrelated (dest_name: "u", dest_type: "Unrelated")
            Instruction::LoadVar("d".to_string()),
            Instruction::Cast { dest_name: "u".to_string(), dest_type: "Unrelated".to_string() },
            Instruction::StoreVar("cast_unrelated_res".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // Check cast results
        let cast_base_res = vm.globals.get("cast_base_res").cloned().unwrap();
        match cast_base_res {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 1); // Should succeed
            }
            _ => panic!("Expected LogicVal"),
        }

        let cast_unrelated_res = vm.globals.get("cast_unrelated_res").cloned().unwrap();
        match cast_unrelated_res {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 0); // Should fail
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_interface_class_casting() {
        let mut vm = VM::new();

        // Register interface class IntfA
        vm.register_class_complete(
            "IntfA",
            None,
            Vec::new(),
            true, // is_interface_class
            vec![],
            HashMap::new(),
            Vec::new(),
            false,
            false,
        );

        // Register class ConcreteImpl implementing IntfA
        vm.register_class_complete(
            "ConcreteImpl",
            None,
            vec!["IntfA".to_string()],
            false, // is_interface_class
            vec![],
            HashMap::new(),
            Vec::new(),
            false,
            false,
        );

        let insts = vec![
            // c = new ConcreteImpl;
            Instruction::NewObject("ConcreteImpl".to_string()),
            Instruction::StoreVar("c".to_string()),

            // Cast c to IntfA (dest_name: "i", dest_type: "IntfA")
            Instruction::LoadVar("c".to_string()),
            Instruction::Cast { dest_name: "i".to_string(), dest_type: "IntfA".to_string() },
            Instruction::StoreVar("cast_res".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // Check cast result
        let cast_res = vm.globals.get("cast_res").cloned().unwrap();
        match cast_res {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 1); // Should succeed
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_randomize_with_constraints() {
        let mut vm = VM::new();
        
        use sv_parser::ast::ExprNode;

        // Create constraint: val >= 50
        let c1 = ExprNode::BinaryOp {
            op: ">=".to_string(),
            lhs: Box::new(ExprNode::Variable("val".to_string())),
            rhs: Box::new(ExprNode::Literal("50".to_string())),
        };
        // Create constraint: val <= 60
        let c2 = ExprNode::BinaryOp {
            op: "<=".to_string(),
            lhs: Box::new(ExprNode::Variable("val".to_string())),
            rhs: Box::new(ExprNode::Literal("60".to_string())),
        };

        let constraint_node = ConstraintNode {
            name: "c_val_range".to_string(),
            exprs: vec![c1, c2],
        };

        // Register class Packet with rand field val
        vm.register_class(
            "Packet",
            None,
            vec![
                VariableNode { name: "val".to_string(), data_type: "int".to_string(), is_rand: true, array_size: None, is_associative: false },
            ],
            HashMap::new(),
            vec![constraint_node],
            false,
        );

        let insts = vec![
            Instruction::NewObject("Packet".to_string()),
            Instruction::StoreVar("pkt".to_string()),

            Instruction::LoadVar("pkt".to_string()),
            Instruction::CallMethod { method_name: "randomize".to_string(), num_args: 0 },
            Instruction::StoreVar("rand_res".to_string()),

            Instruction::LoadVar("pkt".to_string()),
            Instruction::LoadField("val".to_string()),
            Instruction::StoreVar("solved_val".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // Verify randomize success (returns 1)
        let rand_res = vm.globals.get("rand_res").cloned().unwrap();
        match rand_res {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 1);
            }
            _ => panic!("Expected LogicVal"),
        }

        // Verify solved value is within [50, 60]
        let solved_val = vm.globals.get("solved_val").cloned().unwrap();
        match solved_val {
            RuntimeVal::Logic(val) => {
                let num = val.to_u64().unwrap();
                println!("Solved value in unit test: {}", num);
                assert!(num >= 50 && num <= 60, "Value {} not in [50, 60]", num);
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_randomize_with_inside_constraint() {
        let mut vm = VM::new();
        
        use sv_parser::ast::ExprNode;

        // Create constraint: val inside {[200:300]}
        let c1 = ExprNode::BinaryOp {
            op: "inside".to_string(),
            lhs: Box::new(ExprNode::Variable("val".to_string())),
            rhs: Box::new(ExprNode::Literal("[200:300]".to_string())),
        };

        let constraint_node = ConstraintNode {
            name: "c_inside_range".to_string(),
            exprs: vec![c1],
        };

        // Register class Packet with rand field val
        vm.register_class(
            "Packet",
            None,
            vec![
                VariableNode { name: "val".to_string(), data_type: "int".to_string(), is_rand: true, array_size: None, is_associative: false },
            ],
            HashMap::new(),
            vec![constraint_node],
            false,
        );

        let insts = vec![
            Instruction::NewObject("Packet".to_string()),
            Instruction::StoreVar("pkt".to_string()),

            Instruction::LoadVar("pkt".to_string()),
            Instruction::CallMethod { method_name: "randomize".to_string(), num_args: 0 },
            Instruction::StoreVar("rand_res".to_string()),

            Instruction::LoadVar("pkt".to_string()),
            Instruction::LoadField("val".to_string()),
            Instruction::StoreVar("solved_val".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // Verify solved value is within [200, 300]
        let solved_val = vm.globals.get("solved_val").cloned().unwrap();
        match solved_val {
            RuntimeVal::Logic(val) => {
                let num = val.to_u64().unwrap();
                println!("Solved inside value in unit test: {}", num);
                assert!(num >= 200 && num <= 300, "Value {} not in [200, 300]", num);
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_immediate_assertion_execution() {
        let mut vm = VM::new();
        
        use sv_parser::ast::{ExprNode, StmtNode};
        use crate::compiler::Compiler;

        // assert(val == 42) else $display("Assertion failed");
        let cond = ExprNode::BinaryOp {
            op: "==".to_string(),
            lhs: Box::new(ExprNode::Variable("val".to_string())),
            rhs: Box::new(ExprNode::Literal("42".to_string())),
        };
        
        let fail_stmt = StmtNode::Display {
            fmt: "Custom fail callback: val is not 42!".to_string(),
            args: Vec::new(),
        };

        let assert_node = StmtNode::Assert {
            cond,
            success_block: None,
            fail_block: Some(Box::new(fail_stmt)),
        };

        let mut insts = Vec::new();
        Compiler::compile_statement(&assert_node, &mut insts, &HashMap::new());
        insts.push(Instruction::Halt);

        // Case 1: val is 42 (assertion succeeds)
        vm.globals.insert("val".to_string(), RuntimeVal::Logic(LogicVal::from_u64(42, 32)));
        vm.register_process(insts.clone());
        vm.run();

        // Case 2: val is 100 (assertion fails, runs fail block)
        let mut vm2 = VM::new();
        vm2.globals.insert("val".to_string(), RuntimeVal::Logic(LogicVal::from_u64(100, 32)));
        vm2.register_process(insts);
        vm2.run();
    }

    #[test]
    fn test_covergroup_sampling_execution() {
        let mut vm = VM::new();

        use sv_parser::ast::{ExprNode, CovergroupNode, CoverpointNode, BinNode};

        // 1. Define Covergroup AST Node
        let cp_id = CoverpointNode {
            name: "cp_id".to_string(),
            target: ExprNode::MemberSelect {
                receiver: Box::new(ExprNode::Variable("pkt".to_string())),
                field: "id".to_string(),
            },
            bins: vec![
                BinNode { name: "low".to_string(), range: Some((10, 15)), single_val: None },
                BinNode { name: "high".to_string(), range: Some((16, 20)), single_val: None },
            ],
        };

        let cp_data = CoverpointNode {
            name: "cp_data".to_string(),
            target: ExprNode::MemberSelect {
                receiver: Box::new(ExprNode::Variable("pkt".to_string())),
                field: "data".to_string(),
            },
            bins: vec![
                BinNode { name: "low".to_string(), range: Some((100, 110)), single_val: None },
                BinNode { name: "high".to_string(), range: Some((111, 120)), single_val: None },
            ],
        };

        let cg_node = CovergroupNode {
            name: "CovGrp".to_string(),
            coverpoints: vec![cp_id, cp_data],
            crosses: vec![vec!["cp_id".to_string(), "cp_data".to_string()]],
        };

        vm.register_covergroup(cg_node);

        // 2. Register Item class
        vm.register_class(
            "Item",
            None,
            vec![
                VariableNode { name: "id".to_string(), data_type: "int".to_string(), is_rand: false, array_size: None, is_associative: false },
                VariableNode { name: "data".to_string(), data_type: "int".to_string(), is_rand: false, array_size: None, is_associative: false },
            ],
            HashMap::new(),
            Vec::new(),
            false,
        );

        // 3. Register CovGrp class structure in classes so NewObject can instantiate it
        vm.register_class(
            "CovGrp",
            None,
            vec![],
            HashMap::new(),
            Vec::new(),
            false,
        );

        let insts = vec![
            // pkt = new Item;
            Instruction::NewObject("Item".to_string()),
            Instruction::StoreVar("pkt".to_string()),

            // cg = new CovGrp;
            Instruction::NewObject("CovGrp".to_string()),
            Instruction::StoreVar("cg".to_string()),

            // pkt.id = 12; pkt.data = 105;
            Instruction::PushLogic(LogicVal::from_u64(12, 32)),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::StoreField("id".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(105, 32)),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::StoreField("data".to_string()),

            // cg.sample();
            Instruction::LoadVar("cg".to_string()),
            Instruction::CallMethod { method_name: "sample".to_string(), num_args: 0 },

            // pkt.id = 18; pkt.data = 115;
            Instruction::PushLogic(LogicVal::from_u64(18, 32)),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::StoreField("id".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(115, 32)),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::StoreField("data".to_string()),

            // cg.sample();
            Instruction::LoadVar("cg".to_string()),
            Instruction::CallMethod { method_name: "sample".to_string(), num_args: 0 },

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // 4. Verify coverage results
        let inst_data = vm.covergroup_instances.lock().unwrap();
        let cg_inst = inst_data.get("CovGrp").expect("Covergroup CovGrp should have been sampled");
        
        let cp_id_inst = cg_inst.get("cp_id").expect("Coverpoint cp_id should have been sampled");
        assert_eq!(*cp_id_inst.get("low").unwrap_or(&0), 1);
        assert_eq!(*cp_id_inst.get("high").unwrap_or(&0), 1);

        let cp_data_inst = cg_inst.get("cp_data").expect("Coverpoint cp_data should have been sampled");
        assert_eq!(*cp_data_inst.get("low").unwrap_or(&0), 1);
        assert_eq!(*cp_data_inst.get("high").unwrap_or(&0), 1);

        let cross_data = vm.cross_instances.lock().unwrap();
        let cg_cross = cross_data.get("CovGrp").expect("Covergroup CovGrp crosses should have been sampled");
        let cross_inst = cg_cross.get("cp_id_x_cp_data").expect("Cross cp_id_x_cp_data should have been sampled");
        assert_eq!(*cross_inst.get("(12, 105)").unwrap_or(&0), 1);
        assert_eq!(*cross_inst.get("(18, 115)").unwrap_or(&0), 1);
    }

    #[test]
    fn test_dynamic_array_and_queue_ops() {
        let mut vm = VM::new();
        vm.globals.insert("q".to_string(), RuntimeVal::Array(Arc::new(std::sync::Mutex::new(Vec::new()))));
        vm.globals.insert("size_after_new".to_string(), RuntimeVal::Null);
        vm.globals.insert("el1_val".to_string(), RuntimeVal::Null);
        vm.globals.insert("popped_back_val".to_string(), RuntimeVal::Null);
        vm.globals.insert("popped_front_val".to_string(), RuntimeVal::Null);
        vm.globals.insert("el1_after_insert".to_string(), RuntimeVal::Null);
        vm.globals.insert("size_after_delete".to_string(), RuntimeVal::Null);

        let insts = vec![
            // size = 3
            Instruction::PushLogic(LogicVal::from_u64(3, 32)),
            Instruction::NewArray,
            Instruction::StoreVar("q".to_string()),

            // size check
            Instruction::LoadVar("q".to_string()),
            Instruction::CallMethod { method_name: "size".to_string(), num_args: 0 },
            Instruction::StoreVar("size_after_new".to_string()),
            
            // write element 1 to 42
            Instruction::PushLogic(LogicVal::from_u64(42, 32)),
            Instruction::LoadVar("q".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::StoreElement,

            // read element 1
            Instruction::LoadVar("q".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::LoadElement,
            Instruction::StoreVar("el1_val".to_string()),

            // push_back(99)
            Instruction::PushLogic(LogicVal::from_u64(99, 32)),
            Instruction::LoadVar("q".to_string()),
            Instruction::CallMethod { method_name: "push_back".to_string(), num_args: 1 },

            // pop_back()
            Instruction::LoadVar("q".to_string()),
            Instruction::CallMethod { method_name: "pop_back".to_string(), num_args: 0 },
            Instruction::StoreVar("popped_back_val".to_string()),

            // push_front(77)
            Instruction::PushLogic(LogicVal::from_u64(77, 32)),
            Instruction::LoadVar("q".to_string()),
            Instruction::CallMethod { method_name: "push_front".to_string(), num_args: 1 },

            // pop_front()
            Instruction::LoadVar("q".to_string()),
            Instruction::CallMethod { method_name: "pop_front".to_string(), num_args: 0 },
            Instruction::StoreVar("popped_front_val".to_string()),

            // insert(1, 88)
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::PushLogic(LogicVal::from_u64(88, 32)),
            Instruction::LoadVar("q".to_string()),
            Instruction::CallMethod { method_name: "insert".to_string(), num_args: 2 },

            // element 1
            Instruction::LoadVar("q".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::LoadElement,
            Instruction::StoreVar("el1_after_insert".to_string()),

            // delete()
            Instruction::LoadVar("q".to_string()),
            Instruction::CallMethod { method_name: "delete".to_string(), num_args: 0 },

            // size
            Instruction::LoadVar("q".to_string()),
            Instruction::CallMethod { method_name: "size".to_string(), num_args: 0 },
            Instruction::StoreVar("size_after_delete".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        let assert_val = |vm_ref: &VM, name: &str, expected: u64| {
            if let Some(RuntimeVal::Logic(val)) = vm_ref.globals.get(name) {
                assert_eq!(val.to_u64().unwrap(), expected);
            } else {
                panic!("Expected logic value for {}", name);
            }
        };

        assert_val(&vm, "size_after_new", 3);
        assert_val(&vm, "el1_val", 42);
        assert_val(&vm, "popped_back_val", 99);
        assert_val(&vm, "popped_front_val", 77);
        assert_val(&vm, "el1_after_insert", 88);
        assert_val(&vm, "size_after_delete", 0);
    }

    #[test]
    fn test_associative_array_ops() {
        let mut vm = VM::new();
        vm.globals.insert("assoc".to_string(), RuntimeVal::AssociativeArray(Arc::new(std::sync::Mutex::new(HashMap::new()))));
        vm.globals.insert("size_1".to_string(), RuntimeVal::Null);
        vm.globals.insert("exists_val".to_string(), RuntimeVal::Null);
        vm.globals.insert("loaded_val".to_string(), RuntimeVal::Null);
        vm.globals.insert("size_after_delete".to_string(), RuntimeVal::Null);

        let insts = vec![
            // assoc["hello"] = 42
            Instruction::PushLogic(LogicVal::from_u64(42, 32)),
            Instruction::LoadVar("assoc".to_string()),
            Instruction::PushString("hello".to_string()),
            Instruction::StoreElement,

            // assoc.size()
            Instruction::LoadVar("assoc".to_string()),
            Instruction::CallMethod { method_name: "size".to_string(), num_args: 0 },
            Instruction::StoreVar("size_1".to_string()),

            // assoc.exists("hello")
            Instruction::PushString("hello".to_string()),
            Instruction::LoadVar("assoc".to_string()),
            Instruction::CallMethod { method_name: "exists".to_string(), num_args: 1 },
            Instruction::StoreVar("exists_val".to_string()),

            // read assoc["hello"]
            Instruction::LoadVar("assoc".to_string()),
            Instruction::PushString("hello".to_string()),
            Instruction::LoadElement,
            Instruction::StoreVar("loaded_val".to_string()),

            // assoc.delete("hello")
            Instruction::PushString("hello".to_string()),
            Instruction::LoadVar("assoc".to_string()),
            Instruction::CallMethod { method_name: "delete".to_string(), num_args: 1 },

            // assoc.size() after delete
            Instruction::LoadVar("assoc".to_string()),
            Instruction::CallMethod { method_name: "size".to_string(), num_args: 0 },
            Instruction::StoreVar("size_after_delete".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        let assert_val = |vm_ref: &VM, name: &str, expected: u64| {
            if let Some(RuntimeVal::Logic(val)) = vm_ref.globals.get(name) {
                assert_eq!(val.to_u64().unwrap(), expected);
            } else {
                panic!("Expected logic value for {}", name);
            }
        };

        assert_val(&vm, "size_1", 1);
        assert_val(&vm, "exists_val", 1);
        assert_val(&vm, "loaded_val", 42);
        assert_val(&vm, "size_after_delete", 0);
    }

    #[test]
    fn test_clock_cycle_delay() {
        let mut vm = VM::new();

        vm.register_class(
            "dut_if",
            None,
            vec![
                VariableNode { name: "clk".to_string(), data_type: "logic".to_string(), is_rand: false, array_size: None, is_associative: false },
            ],
            HashMap::new(),
            Vec::new(),
            false,
        );

        // Create the interface object
        let vif = Arc::new(ClassInstance::new("dut_if"));
        vif.set_field("clk", RuntimeVal::Logic(LogicVal::from_u64(0, 1)));
        vm.globals.insert("vif".to_string(), RuntimeVal::Object(vif));

        // Process 1: wait for ##2, then store res = 42
        let proc1 = vec![
            Instruction::ClockDelay(2),
            Instruction::PushLogic(LogicVal::from_u64(42, 32)),
            Instruction::StoreVar("res".to_string()),
            Instruction::Halt,
        ];

        // Process 2: toggle clk twice
        let proc2 = vec![
            Instruction::Delay(5),
            Instruction::PushLogic(LogicVal::from_u64(1, 1)),
            Instruction::LoadVar("vif".to_string()),
            Instruction::StoreField("clk".to_string()), // clk toggle 1

            Instruction::Delay(5),
            Instruction::PushLogic(LogicVal::from_u64(0, 1)),
            Instruction::LoadVar("vif".to_string()),
            Instruction::StoreField("clk".to_string()), // clk toggle 2

            Instruction::Halt,
        ];

        vm.register_process(proc1);
        vm.register_process(proc2);
        vm.run();

        assert_eq!(vm.scheduler.current_time(), 10);
        let final_res = vm.globals.get("res").cloned().unwrap();
        match final_res {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 42);
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_string_native_methods() {
        let mut vm = VM::new();

        let insts = vec![
            Instruction::PushString("HelloWorld".to_string()),
            Instruction::StoreVar("s".to_string()),

            // tolower
            Instruction::LoadVar("s".to_string()),
            Instruction::CallMethod { method_name: "tolower".to_string(), num_args: 0 },
            Instruction::StoreVar("lower".to_string()),

            // toupper
            Instruction::LoadVar("s".to_string()),
            Instruction::CallMethod { method_name: "toupper".to_string(), num_args: 0 },
            Instruction::StoreVar("upper".to_string()),

            // substr(1, 4) -> "ello"
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::PushLogic(LogicVal::from_u64(4, 32)),
            Instruction::LoadVar("s".to_string()),
            Instruction::CallMethod { method_name: "substr".to_string(), num_args: 2 },
            Instruction::StoreVar("sub".to_string()),

            // getc(5) -> 'W' (87)
            Instruction::PushLogic(LogicVal::from_u64(5, 32)),
            Instruction::LoadVar("s".to_string()),
            Instruction::CallMethod { method_name: "getc".to_string(), num_args: 1 },
            Instruction::StoreVar("char_val".to_string()),

            // putc(5, 'w' (119))
            Instruction::PushLogic(LogicVal::from_u64(5, 32)),
            Instruction::PushLogic(LogicVal::from_u64(119, 32)),
            Instruction::LoadVar("s".to_string()),
            Instruction::CallMethod { method_name: "putc".to_string(), num_args: 2 },

            // load modified s
            Instruction::LoadVar("s".to_string()),
            Instruction::StoreVar("s_mod".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        assert_eq!(vm.globals.get("lower").unwrap().to_string(), "helloworld");
        assert_eq!(vm.globals.get("upper").unwrap().to_string(), "HELLOWORLD");
        assert_eq!(vm.globals.get("sub").unwrap().to_string(), "ello");
        
        if let Some(RuntimeVal::Logic(val)) = vm.globals.get("char_val") {
            assert_eq!(val.to_u64().unwrap(), 87); // ASCII 'W'
        } else {
            panic!("Expected logic value");
        }

        assert_eq!(vm.globals.get("s_mod").unwrap().to_string(), "Helloworld");
    }

    #[test]
    fn test_semaphore_ops() {
        let mut vm = VM::new();

        let insts = vec![
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::NewSemaphore { keys_specified: true },
            Instruction::StoreVar("sem".to_string()),

            // try_get(1)
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::LoadVar("sem".to_string()),
            Instruction::CallMethod { method_name: "try_get".to_string(), num_args: 1 },
            Instruction::StoreVar("try1".to_string()),

            // try_get(1) again
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::LoadVar("sem".to_string()),
            Instruction::CallMethod { method_name: "try_get".to_string(), num_args: 1 },
            Instruction::StoreVar("try2".to_string()),

            // put(1)
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::LoadVar("sem".to_string()),
            Instruction::CallMethod { method_name: "put".to_string(), num_args: 1 },

            // try_get(1) again
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::LoadVar("sem".to_string()),
            Instruction::CallMethod { method_name: "try_get".to_string(), num_args: 1 },
            Instruction::StoreVar("try3".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        let assert_val = |vm_ref: &VM, name: &str, expected: u64| {
            let val = vm_ref.globals.get(name).unwrap();
            match val {
                RuntimeVal::Logic(v) => {
                    assert_eq!(v.to_u64().unwrap(), expected);
                }
                _ => panic!("Expected logic value for {}", name),
            }
        };

        assert_val(&vm, "try1", 1);
        assert_val(&vm, "try2", 0);
        assert_val(&vm, "try3", 1);
    }

    #[test]
    fn test_randomize_with_inline_constraints() {
        let mut vm = VM::new();
        
        use sv_parser::ast::ExprNode;

        // Class constraint: val >= 50
        let c1 = ExprNode::BinaryOp {
            op: ">=".to_string(),
            lhs: Box::new(ExprNode::Variable("val".to_string())),
            rhs: Box::new(ExprNode::Literal("50".to_string())),
        };
        let constraint_node = ConstraintNode {
            name: "c_val_range".to_string(),
            exprs: vec![c1],
        };

        // Register class Packet
        vm.register_class(
            "Packet",
            None,
            vec![
                VariableNode { name: "val".to_string(), data_type: "int".to_string(), is_rand: true, array_size: None, is_associative: false },
            ],
            HashMap::new(),
            vec![constraint_node],
            false,
        );

        // Inline constraints: val >= 55 && val <= 57
        let inline_c1 = ExprNode::BinaryOp {
            op: ">=".to_string(),
            lhs: Box::new(ExprNode::Variable("val".to_string())),
            rhs: Box::new(ExprNode::Literal("55".to_string())),
        };
        let inline_c2 = ExprNode::BinaryOp {
            op: "<=".to_string(),
            lhs: Box::new(ExprNode::Variable("val".to_string())),
            rhs: Box::new(ExprNode::Literal("57".to_string())),
        };

        let insts = vec![
            Instruction::NewObject("Packet".to_string()),
            Instruction::StoreVar("pkt".to_string()),

            Instruction::LoadVar("pkt".to_string()),
            Instruction::Randomize { inline_constraints: vec![inline_c1, inline_c2] },
            Instruction::StoreVar("rand_res".to_string()),

            Instruction::LoadVar("pkt".to_string()),
            Instruction::LoadField("val".to_string()),
            Instruction::StoreVar("solved_val".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // Verify randomize success (returns 1)
        let rand_res = vm.globals.get("rand_res").cloned().unwrap();
        match rand_res {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 1);
            }
            _ => panic!("Expected LogicVal"),
        }

        // Verify solved value is within [55, 57]
        let solved_val = vm.globals.get("solved_val").cloned().unwrap();
        match solved_val {
            RuntimeVal::Logic(val) => {
                let num = val.to_u64().unwrap();
                println!("Solved value with inline constraints in unit test: {}", num);
                assert!(num >= 55 && num <= 57, "Value {} not in range [55, 57]", num);
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_constraint_and_rand_mode() {
        let mut vm = VM::new();
        
        use sv_parser::ast::ExprNode;

        // Class constraint: val >= 50 && val <= 60 (named c_val_range)
        let c1 = ExprNode::BinaryOp {
            op: ">=".to_string(),
            lhs: Box::new(ExprNode::Variable("val".to_string())),
            rhs: Box::new(ExprNode::Literal("50".to_string())),
        };
        let c2 = ExprNode::BinaryOp {
            op: "<=".to_string(),
            lhs: Box::new(ExprNode::Variable("val".to_string())),
            rhs: Box::new(ExprNode::Literal("60".to_string())),
        };
        let constraint_node = ConstraintNode {
            name: "c_val_range".to_string(),
            exprs: vec![c1, c2],
        };

        // Register class Packet with rand fields val, val2
        vm.register_class(
            "Packet",
            None,
            vec![
                VariableNode { name: "val".to_string(), data_type: "int".to_string(), is_rand: true, array_size: None, is_associative: false },
                VariableNode { name: "val2".to_string(), data_type: "int".to_string(), is_rand: true, array_size: None, is_associative: false },
            ],
            HashMap::new(),
            vec![constraint_node],
            false,
        );

        let insts = vec![
            Instruction::NewObject("Packet".to_string()),
            Instruction::StoreVar("pkt".to_string()),

            // Initially solve constraints, val should be in [50, 60]
            Instruction::LoadVar("pkt".to_string()),
            Instruction::Randomize { inline_constraints: Vec::new() },
            Instruction::StoreVar("rand_res1".to_string()),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::LoadField("val".to_string()),
            Instruction::StoreVar("val_init".to_string()),

            // 1. Disable constraint c_val_range: pkt.c_val_range.constraint_mode(0)
            Instruction::LoadVar("pkt".to_string()),
            Instruction::PushString("c_val_range".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(0, 32)),
            Instruction::ConstraintMode { target_specified: true },

            // Randomize again, and now it should solve val outside [50, 60] (or not bound by it)
            // We force val to solve to 20 via inline constraint.
            Instruction::LoadVar("pkt".to_string()),
            Instruction::Randomize { inline_constraints: vec![ExprNode::BinaryOp {
                op: "==".to_string(),
                lhs: Box::new(ExprNode::Variable("val".to_string())),
                rhs: Box::new(ExprNode::Literal("20".to_string())),
            }] },
            Instruction::StoreVar("rand_res2".to_string()),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::LoadField("val".to_string()),
            Instruction::StoreVar("val_after_disable_c".to_string()),

            // 2. Disable randomization of val2: pkt.val2.rand_mode(0)
            // Let's set val2 to 99 first
            Instruction::PushLogic(LogicVal::from_u64(99, 32)),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::StoreField("val2".to_string()),

            Instruction::LoadVar("pkt".to_string()),
            Instruction::PushString("val2".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(0, 32)),
            Instruction::RandMode { target_specified: true },

            // Randomize again, val2 should remain 99!
            Instruction::LoadVar("pkt".to_string()),
            Instruction::Randomize { inline_constraints: Vec::new() },
            Instruction::StoreVar("rand_res3".to_string()),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::LoadField("val2".to_string()),
            Instruction::StoreVar("val2_after_rand_mode".to_string()),

            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        let assert_val = |vm_ref: &VM, name: &str, expected: u64| {
            let val = vm_ref.globals.get(name).unwrap();
            match val {
                RuntimeVal::Logic(v) => {
                    assert_eq!(v.to_u64().unwrap(), expected);
                }
                _ => panic!("Expected logic value for {}", name),
            }
        };

        assert_val(&vm, "rand_res1", 1);
        let val_init = vm.globals.get("val_init").unwrap().to_string();
        println!("Initial val = {}", val_init);

        assert_val(&vm, "rand_res2", 1);
        assert_val(&vm, "val_after_disable_c", 20); // successfully solved to 20 because class constraint was disabled!

        assert_val(&vm, "rand_res3", 1);
        assert_val(&vm, "val2_after_rand_mode", 99); // remained 99 because randomization was disabled!
    }

    #[test]
    fn test_nba_var_deferred_update() {
        // Verifies that StoreVarNonBlocking defers the update to the NBA region.
        // a = 10 (blocking), then a <= 42 (non-blocking).
        // After the Active region, a should still be 10.
        // After NBA flush, a should be 42.
        let mut vm = VM::new();

        let insts = vec![
            // a = 10 (blocking)
            Instruction::PushLogic(LogicVal::from_u64(10, 32)),
            Instruction::StoreVar("a".to_string()),
            // a <= 42 (non-blocking, deferred to NBA region)
            Instruction::PushLogic(LogicVal::from_u64(42, 32)),
            Instruction::StoreVarNonBlocking("a".to_string()),
            // Read a immediately — should still be 10 because NBA hasn't flushed yet
            Instruction::LoadVar("a".to_string()),
            Instruction::StoreVar("a_before_nba".to_string()),
            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // Before NBA flush, a should have been 10
        let a_before = vm.globals.get("a_before_nba").cloned().unwrap();
        match a_before {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 10, "NBA should not update during Active region");
            }
            _ => panic!("Expected LogicVal"),
        }

        // After run() completes (NBA flushed), a should be 42
        let a_final = vm.globals.get("a").cloned().unwrap();
        match a_final {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 42, "NBA update should be applied after flush");
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_nba_swap_semantics() {
        // The classic NBA swap test:
        //   a = 10; b = 20;
        //   a <= b;  // samples b=20, schedules a=20 for NBA
        //   b <= a;  // samples a=10 (still!), schedules b=10 for NBA
        // After NBA: a=20, b=10 — a correct swap with no race condition.
        let mut vm = VM::new();

        let insts = vec![
            // a = 10
            Instruction::PushLogic(LogicVal::from_u64(10, 32)),
            Instruction::StoreVar("a".to_string()),
            // b = 20
            Instruction::PushLogic(LogicVal::from_u64(20, 32)),
            Instruction::StoreVar("b".to_string()),
            // a <= b (non-blocking: load b, queue a=20)
            Instruction::LoadVar("b".to_string()),
            Instruction::StoreVarNonBlocking("a".to_string()),
            // b <= a (non-blocking: load a which is still 10, queue b=10)
            Instruction::LoadVar("a".to_string()),
            Instruction::StoreVarNonBlocking("b".to_string()),
            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // After NBA flush: a should be 20 (was b), b should be 10 (was a)
        let a_val = vm.globals.get("a").cloned().unwrap();
        let b_val = vm.globals.get("b").cloned().unwrap();

        match a_val {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 20, "a should have b's original value");
            }
            _ => panic!("Expected LogicVal for a"),
        }

        match b_val {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 10, "b should have a's original value");
            }
            _ => panic!("Expected LogicVal for b"),
        }
    }

    #[test]
    fn test_nba_field_deferred_update() {
        // Test StoreFieldNonBlocking: obj.field <= value
        let mut vm = VM::new();

        vm.register_class(
            "Packet",
            None,
            vec![
                VariableNode { name: "data".to_string(), data_type: "int".to_string(), is_rand: false, array_size: None, is_associative: false },
            ],
            HashMap::new(),
            Vec::new(),
            false,
        );

        let insts = vec![
            // pkt = new Packet;
            Instruction::NewObject("Packet".to_string()),
            Instruction::StoreVar("pkt".to_string()),
            // pkt.data = 100 (blocking)
            Instruction::PushLogic(LogicVal::from_u64(100, 32)),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::StoreField("data".to_string()),
            // pkt.data <= 999 (non-blocking, deferred)
            Instruction::PushLogic(LogicVal::from_u64(999, 32)),
            Instruction::LoadVar("pkt".to_string()),
            Instruction::StoreFieldNonBlocking("data".to_string()),
            // Read pkt.data before NBA — should still be 100
            Instruction::LoadVar("pkt".to_string()),
            Instruction::LoadField("data".to_string()),
            Instruction::StoreVar("data_before".to_string()),
            Instruction::Halt,
        ];

        vm.register_process(insts);
        vm.run();

        // Before flush: data should be 100
        let data_before = vm.globals.get("data_before").cloned().unwrap();
        match data_before {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 100);
            }
            _ => panic!("Expected LogicVal"),
        }

        // After flush: read from the object directly
        let pkt = vm.globals.get("pkt").cloned().unwrap();
        if let RuntimeVal::Object(obj) = pkt {
            let data_after = obj.get_field("data").unwrap();
            match data_after {
                RuntimeVal::Logic(val) => {
                    assert_eq!(val.to_u64().unwrap(), 999, "NBA field update should be applied");
                }
                _ => panic!("Expected LogicVal"),
            }
        } else {
            panic!("Expected Object");
        }
    }

    #[test]
    fn test_continuous_assignment() {
        let mut vm = VM::new();
        
        // Initialize global variables
        vm.globals.insert("a".to_string(), RuntimeVal::Logic(LogicVal::from_u64(10, 32)));
        vm.globals.insert("b".to_string(), RuntimeVal::Logic(LogicVal::from_u64(20, 32)));
        vm.globals.insert("c".to_string(), RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
        
        // Compile RHS: a + b
        let rhs_expr = vec![
            Instruction::LoadVar("a".to_string()),
            Instruction::LoadVar("b".to_string()),
            Instruction::Add,
        ];
        
        // Register the continuous assignment: assign c = a + b
        vm.register_continuous_assign("c".to_string(), rhs_expr);
        
        // Initial execution: evaluate once at time 0
        vm.run();
        
        // Verify initial value of c is 30
        let c_val = vm.globals.get("c").cloned().unwrap();
        match c_val {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 30);
            }
            _ => panic!("Expected LogicVal"),
        }
        
        // Now, update 'a' to 40 in a new process to simulate a procedural drive
        let proc = vec![
            Instruction::PushLogic(LogicVal::from_u64(40, 32)),
            Instruction::StoreVar("a".to_string()),
            Instruction::Halt,
        ];
        vm.register_process(proc);
        vm.run();
        
        // Verify 'c' updated to 40 + 20 = 60
        let c_val_new = vm.globals.get("c").cloned().unwrap();
        match c_val_new {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 60);
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_always_comb() {
        let mut vm = VM::new();
        
        vm.globals.insert("curr_state".to_string(), RuntimeVal::Logic(LogicVal::from_u64(1, 32)));
        vm.globals.insert("next_state".to_string(), RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
        
        // always_comb next_state = curr_state + 1
        let body = vec![
            Instruction::LoadVar("curr_state".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::Add,
            Instruction::StoreVar("next_state".to_string()),
        ];
        
        vm.register_always_comb(body);
        vm.run();
        
        // Initial evaluation: next_state = 1 + 1 = 2
        let ns = vm.globals.get("next_state").cloned().unwrap();
        assert_eq!(ns.to_string(), "32'b00000000000000000000000000000010");
        
        // Update curr_state to 5
        let proc = vec![
            Instruction::PushLogic(LogicVal::from_u64(5, 32)),
            Instruction::StoreVar("curr_state".to_string()),
            Instruction::Halt,
        ];
        vm.register_process(proc);
        vm.run();
        
        // next_state should be 5 + 1 = 6
        let ns_new = vm.globals.get("next_state").cloned().unwrap();
        match ns_new {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 6);
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_always_ff_posedge() {
        let mut vm = VM::new();
        
        vm.globals.insert("clk".to_string(), RuntimeVal::Logic(LogicVal::from_u64(0, 1)));
        vm.globals.insert("counter".to_string(), RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
        
        // always @(posedge clk) counter = counter + 1
        let body = vec![
            Instruction::LoadVar("counter".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::Add,
            Instruction::StoreVar("counter".to_string()),
        ];
        
        vm.register_always_ff("@(posedge clk)", body);
        vm.run();
        
        // Since no posedge clk has occurred, counter should still be 0
        let cnt = vm.globals.get("counter").cloned().unwrap();
        match cnt {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 0);
            }
            _ => panic!("Expected LogicVal"),
        }
        
        // Now toggle clk 0 -> 1 (posedge)
        let proc1 = vec![
            Instruction::PushLogic(LogicVal::from_u64(1, 1)),
            Instruction::StoreVar("clk".to_string()),
            Instruction::Halt,
        ];
        vm.register_process(proc1);
        vm.run();
        
        // Counter should have incremented to 1
        let cnt1 = vm.globals.get("counter").cloned().unwrap();
        match cnt1 {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 1);
            }
            _ => panic!("Expected LogicVal"),
        }
        
        // Toggle clk 1 -> 0 (negedge)
        let proc2 = vec![
            Instruction::PushLogic(LogicVal::from_u64(0, 1)),
            Instruction::StoreVar("clk".to_string()),
            Instruction::Halt,
        ];
        vm.register_process(proc2);
        vm.run();
        
        // Counter should still be 1 (always_ff is only posedge clk)
        let cnt2 = vm.globals.get("counter").cloned().unwrap();
        match cnt2 {
            RuntimeVal::Logic(val) => {
                assert_eq!(val.to_u64().unwrap(), 1);
            }
            _ => panic!("Expected LogicVal"),
        }
    }

    #[test]
    fn test_vcd_waveform_generation() {
        let mut vm = VM::new();
        let temp_dir = std::env::temp_dir();
        let vcd_path = temp_dir.join("test_dump.vcd");
        let vcd_path_str = vcd_path.to_str().unwrap().to_string();
        
        // Set VCD file path and enable
        vm.vcd_file_path = Some(vcd_path_str.clone());
        vm.vcd_enabled = true;
        
        vm.globals.insert("clk".to_string(), RuntimeVal::Logic(LogicVal::from_u64(0, 1)));
        vm.globals.insert("sig".to_string(), RuntimeVal::Logic(LogicVal::from_u64(0, 8)));
        
        // Record initial values
        let current_time = vm.scheduler.current_time();
        for (name, val) in &vm.globals {
            vm.vcd_changes.push((current_time, name.clone(), val.clone()));
        }
        
        // Toggle clk at time 5, sig at time 10
        let proc = vec![
            Instruction::Delay(5),
            Instruction::PushLogic(LogicVal::from_u64(1, 1)),
            Instruction::StoreVar("clk".to_string()),
            
            Instruction::Delay(5),
            Instruction::PushLogic(LogicVal::from_u64(42, 8)),
            Instruction::StoreVar("sig".to_string()),
            
            Instruction::Halt,
        ];
        
        vm.register_process(proc);
        vm.run();
        
        // Check that VCD file was written
        assert!(vcd_path.exists(), "VCD file should be generated");
        
        // Read file contents to verify format
        let content = std::fs::read_to_string(&vcd_path).unwrap();
        assert!(content.contains("$timescale"), "VCD should contain timescale");
        assert!(content.contains("clk"), "VCD should contain clk signal declaration");
        assert!(content.contains("sig"), "VCD should contain sig signal declaration");
        assert!(content.contains("#5"), "VCD should contain timestamp #5");
        assert!(content.contains("#10"), "VCD should contain timestamp #10");
        
        // Clean up
        let _ = std::fs::remove_file(vcd_path);
    }

    #[test]
    fn test_dpi_c_linking_and_calling() {
        let mut vm = VM::new();
        let mut loaded = vm.load_dpi_library("/home/varun/freesv/tests/libmock_dpi.so");
        if !loaded {
            loaded = vm.load_dpi_library("tests/libmock_dpi.so");
        }
        if !loaded {
            loaded = vm.load_dpi_library("../../tests/libmock_dpi.so");
        }
        assert!(loaded, "Failed to load libmock_dpi.so");

        vm.register_dpi_import("add_nums".to_string(), "int".to_string(), vec!["int".to_string(), "int".to_string()]);
        vm.register_dpi_import("print_hello".to_string(), "void".to_string(), vec![]);
        vm.register_dpi_import("get_message".to_string(), "string".to_string(), vec!["string".to_string()]);

        let proc = vec![
            Instruction::PushNull,
            Instruction::PushLogic(LogicVal::from_u64(5, 32)),
            Instruction::PushLogic(LogicVal::from_u64(7, 32)),
            Instruction::CallMethod { method_name: "add_nums".to_string(), num_args: 2 },
            
            Instruction::PushNull,
            Instruction::CallMethod { method_name: "print_hello".to_string(), num_args: 0 },
            
            Instruction::PushNull,
            Instruction::PushString("World".to_string()),
            Instruction::CallMethod { method_name: "get_message".to_string(), num_args: 1 },
            
            Instruction::Halt,
        ];

        let pid = vm.register_process(proc);
        vm.run();

        let terminated_proc = &vm.processes[pid];
        assert_eq!(terminated_proc.stack.len(), 3);
        
        match &terminated_proc.stack[0] {
            RuntimeVal::Logic(val) => assert_eq!(val.to_u64().unwrap(), 12),
            _ => panic!("Expected logic val 12"),
        }

        match &terminated_proc.stack[1] {
            RuntimeVal::Null => {}
            _ => panic!("Expected Null for void return of print_hello"),
        }

        match &terminated_proc.stack[2] {
            RuntimeVal::String(s) => assert_eq!(s, "Hello, World!"),
            _ => panic!("Expected string 'Hello, World!'"),
        }
    }

    #[test]
    fn test_concurrent_assertion_observed_region() {
        let mut vm = VM::new();
        
        vm.globals.insert("clk".to_string(), RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
        vm.globals.insert("cond".to_string(), RuntimeVal::Logic(LogicVal::from_u64(1, 32)));
        
        vm.globals.insert("assertion_failed".to_string(), RuntimeVal::Logic(LogicVal::from_u64(0, 32)));
        let fail_insts = vec![
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::StoreVar("assertion_failed".to_string()),
        ];
        
        vm.register_assert_property(
            "posedge clk".to_string(),
            ExprNode::Variable("cond".to_string()),
            None,
            Some(fail_insts),
        );
        
        vm.run();
        
        let trigger_proc = vec![
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::StoreVar("clk".to_string()),
            Instruction::Halt,
        ];
        vm.register_process(trigger_proc);
        vm.run();
        
        let failed_flag = vm.globals.get("assertion_failed").cloned().unwrap();
        assert_eq!(failed_flag.to_string(), "32'b00000000000000000000000000000000");

        let trigger_negedge = vec![
            Instruction::PushLogic(LogicVal::from_u64(0, 32)),
            Instruction::StoreVar("clk".to_string()),
            Instruction::Halt,
        ];
        vm.register_process(trigger_negedge);
        vm.run();

        let trigger_fail = vec![
            Instruction::PushLogic(LogicVal::from_u64(0, 32)),
            Instruction::StoreVar("cond".to_string()),
            Instruction::PushLogic(LogicVal::from_u64(1, 32)),
            Instruction::StoreVar("clk".to_string()),
            Instruction::Halt,
        ];
        vm.register_process(trigger_fail);
        vm.run();
        
        let failed_flag_after = vm.globals.get("assertion_failed").cloned().unwrap();
        assert_eq!(failed_flag_after.to_string(), "32'b00000000000000000000000000000001");
    }
}

fn parse_delay_range(op: &str) -> (usize, usize) {
    if op.starts_with("##[") && op.contains(':') && op.ends_with(']') {
        let trimmed = &op[3..op.len()-1];
        let parts: Vec<&str> = trimmed.split(':').collect();
        if parts.len() == 2 {
            let min = parts[0].parse::<usize>().unwrap_or(1);
            let max = parts[1].parse::<usize>().unwrap_or(1);
            return (min, max);
        }
    } else if op.starts_with("##") {
        let num_str = &op[2..];
        let num = num_str.parse::<usize>().unwrap_or(1);
        return (num, num);
    }
    (0, 0)
}

fn analyze_temporal_expr(cond: &ExprNode) -> Option<(ExprNode, String, Option<ExprNode>, ExprNode)> {
    if let ExprNode::BinaryOp { op, lhs, rhs } = cond {
        if op == "|->" || op == "|=>" {
            let (ant, seq_op, seq_expr) = match &**lhs {
                ExprNode::BinaryOp { op: seq_op_str, lhs: seq_lhs, rhs: seq_rhs } if seq_op_str.starts_with("##") => {
                    ((**seq_lhs).clone(), seq_op_str.clone(), Some((**seq_rhs).clone()))
                }
                _ => {
                    let mut final_op = String::new();
                    if op == "|=>" {
                        final_op = "##1".to_string();
                    }
                    ((**lhs).clone(), final_op, None)
                }
            };
            return Some((ant, seq_op, seq_expr, (**rhs).clone()));
        }
    }
    None
}
