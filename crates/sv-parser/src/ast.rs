#[derive(Debug, Clone, PartialEq)]
pub struct VariableNode {
    pub name: String,
    pub data_type: String,
    pub is_rand: bool,
    pub array_size: Option<usize>,
    pub is_associative: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprNode {
    Literal(String),
    Variable(String),
    BinaryOp {
        op: String,
        lhs: Box<ExprNode>,
        rhs: Box<ExprNode>,
    },
    UnaryOp {
        op: String,
        expr: Box<ExprNode>,
    },
    MemberSelect {
        receiver: Box<ExprNode>,
        field: String,
    },
    ArrayIndex {
        array: Box<ExprNode>,
        index: Box<ExprNode>,
    },
    Call {
        instance: Option<Box<ExprNode>>,
        method_name: String,
        args: Vec<ExprNode>,
    },
    ScopeSelect {
        receiver: Box<ExprNode>,
        member: String,
    },
    New(Vec<ExprNode>),
    Randomize {
        instance: Option<Box<ExprNode>>,
        inline_constraints: Vec<ExprNode>,
    },
    Concat(Vec<ExprNode>),
    Replication {
        count: Box<ExprNode>,
        concat: Box<ExprNode>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtNode {
    Delay(u64),
    Display {
        fmt: String,
        args: Vec<ExprNode>,
    },
    Assert {
        cond: ExprNode,
        success_block: Option<Box<StmtNode>>,
        fail_block: Option<Box<StmtNode>>,
    },
    Assign {
        lhs: ExprNode,
        rhs: ExprNode,
    },
    NonBlockingAssign {
        lhs: ExprNode,
        rhs: ExprNode,
    },
    Call {
        instance: Option<String>,
        method_name: String,
        args: Vec<ExprNode>,
        is_static: bool,
    },
    If {
        cond: ExprNode,
        then_branch: Box<StmtNode>,
        else_branch: Option<Box<StmtNode>>,
    },
    For {
        init: Box<StmtNode>,
        cond: ExprNode,
        step: Box<StmtNode>,
        body: Box<StmtNode>,
    },
    While {
        cond: ExprNode,
        body: Box<StmtNode>,
    },
    Forever(Box<StmtNode>),
    Repeat {
        count: ExprNode,
        body: Box<StmtNode>,
    },
    Case {
        expr: ExprNode,
        items: Vec<(Vec<ExprNode>, StmtNode)>,
        default: Option<Box<StmtNode>>,
    },
    Fork(Vec<StmtNode>),
    BeginEnd(Vec<StmtNode>),
    Trigger(String),
    WaitEvent(String),
    ClockDelay(usize),
    Randomize {
        instance: Option<String>,
        inline_constraints: Vec<ExprNode>,
    },
    ConstraintMode {
        instance: ExprNode,
        constraint_name: Option<String>,
        enable: ExprNode,
    },
    RandMode {
        instance: ExprNode,
        variable_name: Option<String>,
        enable: ExprNode,
    },
    ConcurrentAssert {
        clock: String,
        cond: ExprNode,
        success_block: Option<Box<StmtNode>>,
        fail_block: Option<Box<StmtNode>>,
    },
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MethodNode {
    pub return_type: String,
    pub method_name: String,
    pub arguments: Vec<String>,
    pub body: Vec<StmtNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConstraintNode {
    pub name: String,
    pub exprs: Vec<ExprNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParameterNode {
    pub name: String,
    pub default_value: Option<ExprNode>,
    pub is_localparam: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClassNode {
    pub name: String,
    pub parent_class: Option<String>,
    pub parent_class_parameters: Option<Vec<ParameterNode>>,
    pub implements_classes: Vec<String>,
    pub implements_classes_parameters: Vec<Vec<ParameterNode>>,
    pub is_interface_class: bool,
    pub variables: Vec<VariableNode>,
    pub methods: Vec<MethodNode>,
    pub constraints: Vec<ConstraintNode>,
    pub is_struct: bool,
    pub is_union: bool,
    pub is_packed: bool,
    pub parameters: Vec<ParameterNode>,
    pub nested_classes: Vec<ClassNode>,
}

impl ClassNode {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            parent_class: None,
            parent_class_parameters: None,
            implements_classes: Vec::new(),
            implements_classes_parameters: Vec::new(),
            is_interface_class: false,
            variables: Vec::new(),
            methods: Vec::new(),
            constraints: Vec::new(),
            is_struct: false,
            is_union: false,
            is_packed: false,
            parameters: Vec::new(),
            nested_classes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AlwaysBlockNode {
    pub kind: String, // "always", "always_comb", "always_ff", "always_latch"
    pub event_control: Option<String>, // e.g. "@(posedge clk)"
    pub body: StmtNode,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModuleInstanceNode {
    pub module_name: String,
    pub instance_name: String,
    pub connections: Vec<(String, ExprNode)>,
    pub parameter_overrides: Vec<(Option<String>, ExprNode)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PortNode {
    pub name: String,
    pub width: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModuleNode {
    pub name: String,
    pub ports: Vec<PortNode>,
    pub initial_blocks: Vec<Vec<StmtNode>>,
    pub always_blocks: Vec<AlwaysBlockNode>,
    pub continuous_assigns: Vec<(ExprNode, ExprNode)>,
    pub instances: Vec<ModuleInstanceNode>,
    pub parameters: Vec<ParameterNode>,
    pub generates: Vec<GenerateNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModportPort {
    pub dir: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModportNode {
    pub name: String,
    pub ports: Vec<ModportPort>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClockingItem {
    pub dir: String,
    pub skew: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClockingBlockNode {
    pub name: String,
    pub clock_event: String,
    pub items: Vec<ClockingItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InterfaceNode {
    pub name: String,
    pub variables: Vec<VariableNode>,
    pub modports: Vec<ModportNode>,
    pub clocking_blocks: Vec<ClockingBlockNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GenerateElement {
    Initial(Vec<StmtNode>),
    Always(AlwaysBlockNode),
    Assign(ExprNode, ExprNode),
    Instance(ModuleInstanceNode),
    Parameter(ParameterNode),
    Generate(Box<GenerateNode>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GenerateNode {
    pub cond: Option<ExprNode>,
    pub loop_var: Option<String>,
    pub loop_start: Option<ExprNode>,
    pub loop_end: Option<ExprNode>,
    pub then_branch: Vec<GenerateElement>,
    pub else_branch: Option<Vec<GenerateElement>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BinNode {
    pub name: String,
    pub range: Option<(i64, i64)>,
    pub single_val: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CoverpointNode {
    pub name: String,
    pub target: ExprNode,
    pub bins: Vec<BinNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CovergroupNode {
    pub name: String,
    pub coverpoints: Vec<CoverpointNode>,
    pub crosses: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ASTNode {
    Class(ClassNode),
    Module(ModuleNode),
    Interface(InterfaceNode),
    Covergroup(CovergroupNode),
    EnumConstant(String, u64),
    DpiImport {
        name: String,
        return_type: String,
        arguments: Vec<String>,
    },
}
