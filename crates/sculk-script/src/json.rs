//! Local JSON values. No network or filesystem facilities.
use crate::RuntimeError;
use serde_json::Value;
use std::sync::Arc;

const MAX_BYTES: usize = 16_384;
const MAX_DEPTH: usize = 12;
const MAX_NODES: usize = 256;

#[derive(Clone, Eq, PartialEq)]
pub struct JsonValue {
    value: Arc<Value>,
    units: usize,
}

impl JsonValue {
    pub fn parse(text: &str) -> Result<Self, RuntimeError> {
        if text.len() > MAX_BYTES {
            return Err(RuntimeError::InvalidJson);
        }
        let value: Value = serde_json::from_str(text).map_err(|_| RuntimeError::InvalidJson)?;
        Self::bounded(value)
    }

    pub(crate) fn get(&self, key: &str) -> Option<&Value> {
        self.value.as_object()?.get(key)
    }

    pub(crate) fn item(&self, index: usize) -> Option<&Value> {
        self.value.as_array()?.get(index)
    }

    pub(crate) fn subvalue(value: Value) -> Self {
        Self::bounded(value).expect("subtree of a bounded JSON value")
    }

    pub(crate) fn work(&self) -> usize {
        self.units
    }

    pub(crate) fn serialize(&self) -> Result<String, RuntimeError> {
        serde_json::to_string(&self.value).map_err(|_| RuntimeError::InvalidJson)
    }

    fn bounded(value: Value) -> Result<Self, RuntimeError> {
        let mut nodes = 0;
        let mut text_bytes = 0;
        let mut stack = vec![(&value, 1)];
        while let Some((node, depth)) = stack.pop() {
            nodes += 1;
            if depth > MAX_DEPTH || nodes > MAX_NODES {
                return Err(RuntimeError::InvalidJson);
            }
            match node {
                Value::Array(items) => stack.extend(items.iter().map(|child| (child, depth + 1))),
                Value::Object(entries) => {
                    for (key, child) in entries {
                        text_bytes += key.len();
                        stack.push((child, depth + 1));
                    }
                }
                Value::String(text) => text_bytes += text.len(),
                _ => {}
            }
        }
        Ok(Self {
            value: Arc::new(value),
            units: nodes + text_bytes.div_ceil(64),
        })
    }
}
