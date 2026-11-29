use serde::de::{Deserializer, Error as _};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

/// Marker that serializes as `"2.0"` and rejects every other version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JsonRpc;

impl Serialize for JsonRpc {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str("2.0")
    }
}

impl<'de> Deserialize<'de> for JsonRpc {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match String::deserialize(d)?.as_str() {
            "2.0" => Ok(JsonRpc),
            other => Err(D::Error::custom(format!(
                "expected jsonrpc \"2.0\", got {other:?}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub jsonrpc: JsonRpc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// A message from the core that no request is waiting for: it has a method and no id.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    pub jsonrpc: JsonRpc,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub jsonrpc: JsonRpc,
    /// `null` when the request was too broken to carry an id.
    #[serde(default)]
    pub id: Value,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Result(Value),
    Error(RpcError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    pub data: ErrorData,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorData {
    pub kind: ErrorKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Parse,
    InvalidRequest,
    MethodNotFound,
    Invalid,
    NotFound,
    Exited,
    /// A wait ran out of time.
    Timeout,
    /// A paste that could run commands, refused until the client sets `allow_unsafe`.
    UnsafePaste,
    /// The call needs the `control` role on the terminal.
    NotControl,
    /// Another session that exists has the name.
    NameTaken,
    Version,
    Internal,
    /// A kind from a newer core.
    #[serde(other)]
    Other,
}

impl ErrorKind {
    fn code(self) -> i32 {
        match self {
            ErrorKind::Parse => -32700,
            ErrorKind::InvalidRequest => -32600,
            ErrorKind::MethodNotFound => -32601,
            ErrorKind::Invalid => -32602,
            ErrorKind::Internal => -32603,
            _ => -32000,
        }
    }
}

impl RpcError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> RpcError {
        RpcError {
            code: kind.code(),
            message: message.into(),
            data: ErrorData { kind, hint: None },
        }
    }

    pub fn hint(mut self, hint: impl Into<String>) -> RpcError {
        self.data.hint = Some(hint.into());
        self
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        match &self.data.hint {
            Some(hint) => write!(f, " ({hint})"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for RpcError {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_has_the_wire_shape() {
        let request = Request {
            jsonrpc: JsonRpc,
            id: Some(json!(1)),
            method: "hello".into(),
            params: json!({"version": 1}),
        };
        assert_eq!(
            serde_json::to_string(&request).unwrap(),
            r#"{"jsonrpc":"2.0","id":1,"method":"hello","params":{"version":1}}"#
        );
    }

    #[test]
    fn error_reply_carries_kind_and_hint() {
        let line = r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32000,"message":"no terminal t9","data":{"kind":"not_found","hint":"run ls"}}}"#;
        let Response {
            id,
            outcome: Outcome::Error(e),
            ..
        } = serde_json::from_str(line).unwrap()
        else {
            panic!("expected an error reply");
        };
        assert_eq!(id, json!(3));
        assert_eq!(
            (e.data.kind, e.data.hint.as_deref()),
            (ErrorKind::NotFound, Some("run ls"))
        );
    }

    #[test]
    fn result_reply_round_trips() {
        let reply = Response {
            jsonrpc: JsonRpc,
            id: json!("a"),
            outcome: Outcome::Result(json!({"x": 1})),
        };
        let line = serde_json::to_string(&reply).unwrap();
        assert_eq!(line, r#"{"jsonrpc":"2.0","id":"a","result":{"x":1}}"#);
        assert!(matches!(
            serde_json::from_str::<Response>(&line).unwrap().outcome,
            Outcome::Result(_)
        ));
    }

    #[test]
    fn a_notification_has_no_id() {
        let n = Notification {
            jsonrpc: JsonRpc,
            method: "terminal.screen".into(),
            params: json!({"id": "t1"}),
        };
        assert_eq!(
            serde_json::to_string(&n).unwrap(),
            r#"{"jsonrpc":"2.0","method":"terminal.screen","params":{"id":"t1"}}"#
        );
    }

    #[test]
    fn other_jsonrpc_versions_are_rejected() {
        assert!(serde_json::from_str::<Request>(r#"{"jsonrpc":"1.0","method":"x"}"#).is_err());
    }

    #[test]
    fn unknown_kind_becomes_other() {
        let data: ErrorData = serde_json::from_str(r#"{"kind":"from_the_future"}"#).unwrap();
        assert_eq!(data.kind, ErrorKind::Other);
    }

    #[test]
    fn code_follows_kind() {
        assert_eq!(RpcError::new(ErrorKind::MethodNotFound, "m").code, -32601);
        assert_eq!(RpcError::new(ErrorKind::Version, "v").code, -32000);
    }
}
