use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use crate::value::LogicVal;

#[derive(Debug)]
pub struct EventState {
    pub waiters: Vec<usize>,
}

impl EventState {
    pub fn new() -> Self {
        Self { waiters: Vec::new() }
    }
}

#[derive(Debug)]
pub struct MailboxState {
    pub queue: VecDeque<RuntimeVal>,
    pub bound: usize,
    pub put_waiters: Vec<usize>,
    pub get_waiters: Vec<usize>,
}

impl MailboxState {
    pub fn new(bound: usize) -> Self {
        Self {
            queue: VecDeque::new(),
            bound,
            put_waiters: Vec::new(),
            get_waiters: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub struct SemaphoreState {
    pub keys: usize,
    pub waiters: Vec<(usize, usize)>, // (waiter_pid, keys_needed)
}

impl SemaphoreState {
    pub fn new(keys: usize) -> Self {
        Self {
            keys,
            waiters: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum RuntimeVal {
    Logic(LogicVal),
    Object(Arc<ClassInstance>),
    String(String),
    Event(Arc<Mutex<EventState>>),
    Array(Arc<Mutex<Vec<RuntimeVal>>>),
    AssociativeArray(Arc<Mutex<HashMap<String, RuntimeVal>>>),
    Mailbox(Arc<Mutex<MailboxState>>),
    Semaphore(Arc<Mutex<SemaphoreState>>),
    Null,
}

impl RuntimeVal {
    pub fn is_true(&self) -> bool {
        match self {
            RuntimeVal::Logic(val) => val.is_true(),
            RuntimeVal::Object(_) => true,
            RuntimeVal::String(s) => !s.is_empty(),
            RuntimeVal::Event(_) => true,
            RuntimeVal::Array(_) => true,
            RuntimeVal::AssociativeArray(_) => true,
            RuntimeVal::Mailbox(_) => true,
            RuntimeVal::Semaphore(_) => true,
            RuntimeVal::Null => false,
        }
    }

    pub fn to_string(&self) -> String {
        match self {
            RuntimeVal::Logic(val) => val.to_string(),
            RuntimeVal::Object(obj) => format!("handle to Class {}", obj.class_name),
            RuntimeVal::String(s) => s.clone(),
            RuntimeVal::Event(_) => "event".to_string(),
            RuntimeVal::Array(_) => "array".to_string(),
            RuntimeVal::AssociativeArray(_) => "associative_array".to_string(),
            RuntimeVal::Mailbox(_) => "mailbox".to_string(),
            RuntimeVal::Semaphore(_) => "semaphore".to_string(),
            RuntimeVal::Null => "null".to_string(),
        }
    }

    pub fn equal_to(&self, other: &Self) -> bool {
        match (self, other) {
            (RuntimeVal::Logic(a), RuntimeVal::Logic(b)) => a == b,
            (RuntimeVal::String(a), RuntimeVal::String(b)) => a == b,
            (RuntimeVal::Event(a), RuntimeVal::Event(b)) => Arc::ptr_eq(a, b),
            (RuntimeVal::Array(a), RuntimeVal::Array(b)) => Arc::ptr_eq(a, b),
            (RuntimeVal::AssociativeArray(a), RuntimeVal::AssociativeArray(b)) => Arc::ptr_eq(a, b),
            (RuntimeVal::Mailbox(a), RuntimeVal::Mailbox(b)) => Arc::ptr_eq(a, b),
            (RuntimeVal::Semaphore(a), RuntimeVal::Semaphore(b)) => Arc::ptr_eq(a, b),
            (RuntimeVal::Object(a), RuntimeVal::Object(b)) => Arc::ptr_eq(a, b),
            (RuntimeVal::Object(_), RuntimeVal::Null) => false,
            (RuntimeVal::Null, RuntimeVal::Object(_)) => false,
            (RuntimeVal::Null, RuntimeVal::Null) => true,
            _ => false,
        }
    }
}

impl PartialEq for RuntimeVal {
    fn eq(&self, other: &Self) -> bool {
        self.equal_to(other)
    }
}


#[derive(Debug)]
pub struct ClassInstance {
    pub class_name: String,
    pub fields: Mutex<HashMap<String, RuntimeVal>>,
    pub disabled_constraints: Mutex<std::collections::HashSet<String>>,
    pub inactive_rand_fields: Mutex<std::collections::HashSet<String>>,
    pub all_constraints_disabled: Mutex<bool>,
    pub all_rand_disabled: Mutex<bool>,
}

impl ClassInstance {
    pub fn new(class_name: &str) -> Self {
        Self {
            class_name: class_name.to_string(),
            fields: Mutex::new(HashMap::new()),
            disabled_constraints: Mutex::new(std::collections::HashSet::new()),
            inactive_rand_fields: Mutex::new(std::collections::HashSet::new()),
            all_constraints_disabled: Mutex::new(false),
            all_rand_disabled: Mutex::new(false),
        }
    }

    pub fn set_field(&self, name: &str, val: RuntimeVal) {
        let mut fields = self.fields.lock().unwrap();
        fields.insert(name.to_string(), val);
    }

    pub fn get_field(&self, name: &str) -> Option<RuntimeVal> {
        let fields = self.fields.lock().unwrap();
        fields.get(name).cloned()
    }
}
