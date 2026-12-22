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
