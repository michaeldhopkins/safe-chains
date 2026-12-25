/// Why `parse_input` failed. Unreadable input, an unknown event, and a directory the hook cannot
/// place refuse; a foreign tool or a declined workspace abstains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseFault {
    Unparseable,
    UnknownEvent,
    Unplaceable,
    ForeignTool,
    Declined,
}

#[derive(Debug)]
pub struct ParseError {
    pub fault: ParseFault,
    pub message: String,
}

impl ParseError {
    pub fn unparseable(message: impl Into<String>) -> Self {
        Self { fault: ParseFault::Unparseable, message: message.into() }
    }

    pub fn unknown_event(message: impl Into<String>) -> Self {
        Self { fault: ParseFault::UnknownEvent, message: message.into() }
    }

    pub fn unplaceable(message: impl Into<String>) -> Self {
        Self { fault: ParseFault::Unplaceable, message: message.into() }
    }

    pub fn foreign_tool(message: impl Into<String>) -> Self {
        Self { fault: ParseFault::ForeignTool, message: message.into() }
    }

    pub fn declined(message: impl Into<String>) -> Self {
        Self { fault: ParseFault::Declined, message: message.into() }
    }

    pub fn refuses(&self) -> bool {
        matches!(self.fault, ParseFault::Unparseable | ParseFault::UnknownEvent | ParseFault::Unplaceable)
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ParseError {}

/// Why a hook refuses before it has a verdict. The same cause uses the same sentence on every target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalCause {
    Unreadable,
    Unplaceable,
    Crashed,
    TooSlow,
}

impl RefusalCause {
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Unreadable | Self::Unplaceable => "safe-chains could not read the hook input",
            Self::Crashed => "safe-chains did not approve this, and the command did not run. safe-chains could not classify the command.",
            Self::TooSlow => "safe-chains did not approve this, and the command did not run. Checking the command took too long.",
        }
    }

    pub fn ask_sentence(self) -> &'static str {
        match self {
            Self::TooSlow => "safe-chains did not auto-approve this, so please confirm. Checking the command took too long.",
            _ => self.sentence(),
        }
    }
}
