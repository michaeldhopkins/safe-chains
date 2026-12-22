//! One read of an Antigravity envelope, then one judgment.
//!
//! The hook passes the bytes it read. Empty input, including whitespace, is not an envelope:
//! release 0.246.2 rejects it in `parse_input` and the hook exits 0 with no stdout. That silence
//! stays. A read that fails, bytes that are not UTF-8, and any other text that is not a JSON
//! object are malformed. A JSON `null` is a present value of the wrong type, not an omitted key.
//!
//! serde_json keeps the last value of a repeated key and drops the earlier ones. A key this hook
//! reads is malformed when it appears twice, so neither copy is used and the command is not
//! approved because one of them was well typed.

#[path = "json_value.rs"]
mod json_value;

use json_value::Json;

pub const UNREADABLE_REASON: &str = "The request could not be read.";

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeField {
    ToolCall = 1 << 0,
    Name = 1 << 1,
    Args = 1 << 2,
    CommandLine = 1 << 3,
    ArgCwd = 1 << 4,
    Cwd = 1 << 5,
    WorkspacePaths = 1 << 6,
    ConversationId = 1 << 7,
}

impl EnvelopeField {
    pub const ALL: [Self; 8] =
        [Self::ToolCall, Self::Name, Self::Args, Self::CommandLine, Self::ArgCwd, Self::Cwd, Self::WorkspacePaths, Self::ConversationId];
}

#[derive(Clone, Copy, Debug)]
pub struct FieldChecks(u8);

impl FieldChecks {
    pub const ALL: Self = Self(0xff);

    pub fn without(self, field: EnvelopeField) -> Self {
        Self(self.0 & !(field as u8))
    }

    fn holds(self, field: EnvelopeField) -> bool {
        self.0 & (field as u8) != 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadyEnvelope {
    pub command: String,
    pub cwd: Option<String>,
    pub workspace_paths: Vec<String>,
    pub arg_cwd: Option<String>,
    pub conversation_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirRead {
    pub cwd: Option<String>,
    pub workspace_paths: Vec<String>,
    pub arg_cwd: Option<String>,
    pub conversation_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvelopeJudgment {
    /// A string `toolCall.name` names a tool this hook does not judge, or the input is empty.
    Silent,
    /// The request could not be read. Ask, or deny when the format denies.
    Unreadable,
    Ready(ReadyEnvelope),
}

/// What the hook read. Empty bytes are not an envelope. A failed read is malformed.
pub enum Stdin<'a> {
    Bytes(&'a [u8]),
    ReadFailed,
}

impl<'a, T: AsRef<[u8]> + ?Sized> From<&'a T> for Stdin<'a> {
    fn from(value: &'a T) -> Self {
        Self::Bytes(value.as_ref())
    }
}

impl<'a> From<std::io::Result<&'a [u8]>> for Stdin<'a> {
    fn from(read: std::io::Result<&'a [u8]>) -> Self {
        match read {
            Ok(bytes) => Self::Bytes(bytes),
            Err(_) => Self::ReadFailed,
        }
    }
}

pub fn judge_envelope<'a>(stdin: impl Into<Stdin<'a>>) -> EnvelopeJudgment {
    judge_envelope_checking(stdin, FieldChecks::ALL)
}

pub fn judge_envelope_checking<'a>(stdin: impl Into<Stdin<'a>>, checks: FieldChecks) -> EnvelopeJudgment {
    match read(stdin.into()) {
        Read::Empty => EnvelopeJudgment::Silent,
        Read::Garbage => EnvelopeJudgment::Unreadable,
        Read::Object(fields) => judge_fields(&fields, checks),
    }
}

pub fn read_dirs(stdin: &str) -> Option<DirRead> {
    let Read::Object(fields) = read(stdin.into()) else { return None };
    if !dirs_readable(&fields) {
        return None;
    }
    Some(dirs_from(&fields))
}

#[derive(Clone)]
enum Presence<T> {
    Absent,
    Valid(T),
    Malformed,
}

struct Call {
    name: Presence<String>,
    args: Presence<Args>,
}

struct Args {
    command_line: Presence<String>,
    cwd: Presence<String>,
}

struct Fields {
    tool_call: Presence<Call>,
    cwd: Presence<String>,
    workspace_paths: Presence<Vec<String>>,
    conversation_id: Presence<String>,
}

enum Read {
    Empty,
    Garbage,
    Object(Fields),
}

fn read(stdin: Stdin<'_>) -> Read {
    let Stdin::Bytes(bytes) = stdin else {
        return Read::Garbage;
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Read::Garbage;
    };
    if text.trim().is_empty() {
        return Read::Empty;
    }
    match serde_json::from_str::<Json>(text) {
        Ok(Json::Object(pairs)) => Read::Object(fields_of(&pairs)),
        _ => Read::Garbage,
    }
}

fn judge_fields(fields: &Fields, checks: FieldChecks) -> EnvelopeJudgment {
    if let Presence::Valid(call) = &fields.tool_call
        && let Presence::Valid(name) = &call.name
        && name != "run_command"
    {
        return EnvelopeJudgment::Silent;
    }
    if EnvelopeField::ALL.into_iter().any(|field| checks.holds(field) && field_bad(fields, field)) {
        return EnvelopeJudgment::Unreadable;
    }
    EnvelopeJudgment::Ready(ready_from(fields))
}

fn field_bad(fields: &Fields, field: EnvelopeField) -> bool {
    match field {
        EnvelopeField::ToolCall => !matches!(fields.tool_call, Presence::Valid(_)),
        EnvelopeField::Name => matches!(&fields.tool_call, Presence::Valid(call) if !matches!(call.name, Presence::Valid(_))),
        EnvelopeField::Args => matches!(&fields.tool_call, Presence::Valid(call) if matches!(call.args, Presence::Malformed)),
        EnvelopeField::CommandLine => command_missing(fields),
        EnvelopeField::ArgCwd => {
            matches!(&fields.tool_call, Presence::Valid(call) if matches!(&call.args, Presence::Valid(args) if matches!(args.cwd, Presence::Malformed)))
        }
        EnvelopeField::Cwd => matches!(fields.cwd, Presence::Malformed),
        EnvelopeField::WorkspacePaths => matches!(fields.workspace_paths, Presence::Malformed),
        EnvelopeField::ConversationId => matches!(fields.conversation_id, Presence::Malformed),
    }
}

/// A missing or wrong-typed command. A wrong-typed `args` object is that field's own check, so
/// removing this one still leaves the args check in place.
fn command_missing(fields: &Fields) -> bool {
    let Presence::Valid(call) = &fields.tool_call else { return false };
    match &call.args {
        Presence::Absent => true,
        Presence::Valid(args) => !matches!(args.command_line, Presence::Valid(_)),
        Presence::Malformed => false,
    }
}

fn ready_from(fields: &Fields) -> ReadyEnvelope {
    let (command, arg_cwd) = command_of(fields);
    ReadyEnvelope {
        command,
        cwd: owned_string(&fields.cwd),
        workspace_paths: owned_paths(&fields.workspace_paths),
        arg_cwd,
        conversation_id: owned_string(&fields.conversation_id),
    }
}

fn command_of(fields: &Fields) -> (String, Option<String>) {
    let Presence::Valid(call) = &fields.tool_call else { return (String::new(), None) };
    let Presence::Valid(args) = &call.args else { return (String::new(), None) };
    let command = match &args.command_line {
        Presence::Valid(command) => command.clone(),
        _ => String::new(),
    };
    let arg_cwd = match &args.cwd {
        Presence::Valid(cwd) => Some(cwd.clone()),
        _ => None,
    };
    (command, arg_cwd)
}

fn owned_string(value: &Presence<String>) -> Option<String> {
    match value {
        Presence::Valid(text) => Some(text.clone()),
        _ => None,
    }
}

fn owned_paths(value: &Presence<Vec<String>>) -> Vec<String> {
    match value {
        Presence::Valid(paths) => paths.clone(),
        _ => Vec::new(),
    }
}

fn dirs_readable(fields: &Fields) -> bool {
    !matches!(fields.tool_call, Presence::Malformed)
        && !matches!(fields.cwd, Presence::Malformed)
        && !matches!(fields.workspace_paths, Presence::Malformed)
        && !matches!(fields.conversation_id, Presence::Malformed)
        && match &fields.tool_call {
            Presence::Valid(call) => dir_call_readable(call),
            _ => true,
        }
}

fn dir_call_readable(call: &Call) -> bool {
    if matches!(call.name, Presence::Malformed) || matches!(call.args, Presence::Malformed) {
        return false;
    }
    let Presence::Valid(args) = &call.args else { return true };
    !matches!(args.command_line, Presence::Malformed) && !matches!(args.cwd, Presence::Malformed)
}

fn dirs_from(fields: &Fields) -> DirRead {
    let call = match &fields.tool_call {
        Presence::Valid(call) => Some(call),
        _ => None,
    };
    let shell = call.is_none_or(|call| match &call.name {
        Presence::Valid(name) => name == "run_command",
        _ => true,
    });
    let arg_cwd = if shell { call.and_then(args_cwd) } else { None };
    DirRead {
        cwd: owned_string(&fields.cwd),
        workspace_paths: owned_paths(&fields.workspace_paths),
        arg_cwd,
        conversation_id: owned_string(&fields.conversation_id),
    }
}

fn args_cwd(call: &Call) -> Option<String> {
    let Presence::Valid(args) = &call.args else { return None };
    owned_string(&args.cwd)
}

fn fields_of(pairs: &[(String, Json)]) -> Fields {
    Fields {
        tool_call: call_of(keyed(pairs, "toolCall")),
        cwd: as_string(keyed(pairs, "cwd")),
        workspace_paths: as_paths(keyed(pairs, "workspacePaths")),
        conversation_id: as_string(keyed(pairs, "conversationId")),
    }
}

fn call_of(value: Presence<&Json>) -> Presence<Call> {
    match value {
        Presence::Absent => Presence::Absent,
        Presence::Malformed => Presence::Malformed,
        Presence::Valid(Json::Object(pairs)) => {
            Presence::Valid(Call { name: as_string(keyed(pairs, "name")), args: args_of(keyed(pairs, "args")) })
        }
        Presence::Valid(_) => Presence::Malformed,
    }
}

fn args_of(value: Presence<&Json>) -> Presence<Args> {
    match value {
        Presence::Absent => Presence::Absent,
        Presence::Malformed => Presence::Malformed,
        Presence::Valid(Json::Object(pairs)) => {
            Presence::Valid(Args { command_line: as_string(keyed(pairs, "CommandLine")), cwd: as_string(keyed(pairs, "Cwd")) })
        }
        Presence::Valid(_) => Presence::Malformed,
    }
}

/// The first copy of `key` wins the slot only when it is the only copy. A second copy is malformed.
fn keyed<'a>(pairs: &'a [(String, Json)], key: &str) -> Presence<&'a Json> {
    let mut found = None;
    for (name, value) in pairs {
        if name != key {
            continue;
        }
        if found.is_some() {
            return Presence::Malformed;
        }
        found = Some(value);
    }
    match found {
        Some(value) => Presence::Valid(value),
        None => Presence::Absent,
    }
}

fn as_string(value: Presence<&Json>) -> Presence<String> {
    match value {
        Presence::Absent => Presence::Absent,
        Presence::Malformed => Presence::Malformed,
        Presence::Valid(Json::String(text)) => Presence::Valid(text.clone()),
        Presence::Valid(_) => Presence::Malformed,
    }
}

fn as_paths(value: Presence<&Json>) -> Presence<Vec<String>> {
    match value {
        Presence::Absent => Presence::Absent,
        Presence::Malformed => Presence::Malformed,
        Presence::Valid(Json::Array(items)) => paths_of(items),
        Presence::Valid(_) => Presence::Malformed,
    }
}

fn paths_of(items: &[Json]) -> Presence<Vec<String>> {
    let mut paths = Vec::with_capacity(items.len());
    for item in items {
        let Json::String(text) = item else { return Presence::Malformed };
        paths.push(text.clone());
    }
    Presence::Valid(paths)
}
