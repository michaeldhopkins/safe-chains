use toml_edit::{ImDocument, Item, Key, TableLike};

#[derive(Debug)]
pub(super) enum Step {
    Key(String),
    Index(usize),
}

#[derive(Debug)]
pub(super) struct Refusal {
    pub message: String,
    at: Vec<Step>,
}

impl Refusal {
    pub(super) fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), at: Vec::new() }
    }

    pub(super) fn at_key(message: impl Into<String>, key: &str) -> Self {
        Self::new(message).under(key)
    }

    pub(super) fn under(mut self, key: &str) -> Self {
        self.at.insert(0, Step::Key(key.to_string()));
        self
    }

    pub(super) fn under_entry(mut self, key: &str, index: usize) -> Self {
        self.at.insert(0, Step::Index(index));
        self.under(key)
    }

    /// The message with the refused key and its line, where both can be found.
    pub(super) fn located(&self, source: &str) -> String {
        let Some(Step::Key(name)) = self.at.last() else {
            return self.message.clone();
        };
        let Some(line) = line_of(source, &self.at) else {
            return self.message.clone();
        };
        if self.message.contains(&format!("`{name}`")) || !is_plain_key(name) {
            format!("{}, line {line}", self.message)
        } else {
            format!("{}: `{name}`, line {line}", self.message)
        }
    }
}

fn is_plain_key(name: &str) -> bool {
    name.len() <= 40 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub(super) fn line_at(source: &str, offset: usize) -> usize {
    source.bytes().take(offset).filter(|&b| b == b'\n').count() + 1
}

fn line_of(source: &str, at: &[Step]) -> Option<usize> {
    let document = ImDocument::parse(source).ok()?;
    start_in(document.as_table(), at).map(|start| line_at(source, start))
}

fn start_in(table: &dyn TableLike, at: &[Step]) -> Option<usize> {
    let [Step::Key(name), rest @ ..] = at else {
        return None;
    };
    let (key, item) = table.get_key_value(name)?;
    match rest {
        [] => start_of(key, item),
        [Step::Index(index), deeper @ ..] => start_in(entry(item, *index)?, deeper),
        _ => start_in(item.as_table_like()?, rest),
    }
}

fn entry(item: &Item, index: usize) -> Option<&dyn TableLike> {
    if let Some(tables) = item.as_array_of_tables() {
        return tables.get(index).map(|table| table as &dyn TableLike);
    }
    item.as_array()?.get(index)?.as_inline_table().map(|table| table as &dyn TableLike)
}

fn start_of(key: &Key, item: &Item) -> Option<usize> {
    let span = key.span().or_else(|| item.span()).or_else(|| item.as_array_of_tables()?.get(0)?.span());
    span.map(|span| span.start)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use crate::registry::custom::project_policy::{explain_refusal, load_project_entries};

    proptest! {
        #[test]
        fn a_refused_key_is_located_on_its_own_line(
            key in "zz_[a-z]{2,10}",
            padding in 0usize..5,
            depth in 0usize..3,
        ) {
            let mut source = "# filler\n".repeat(padding);
            source.push_str("[[command]]\nname = \"ok\"\n");
            let mut table = "command".to_string();
            for level in 0..depth {
                table.push_str(".sub");
                source.push_str(&format!("[[{table}]]\nname = \"s{level}\"\n"));
            }
            let line = source.lines().count() + 1;
            source.push_str(&format!("{key} = 1\n"));

            let reason = load_project_entries(&source, None).map(|_| ()).expect_err("must refuse");
            prop_assert!(!reason.contains(&key), "unpinned refusal repeated the file: {reason}");
            let explained = explain_refusal(&source, reason);
            let place = format!("`{key}`, line {line}");
            prop_assert!(explained.ends_with(&place), "{explained}");
        }
    }
}
