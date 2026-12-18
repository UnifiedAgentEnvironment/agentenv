#[derive(Debug, PartialEq, Eq)]
pub(super) enum TreeRow {
    Root(String),
    Expanded(String),
    Branch {
        label: String,
        ancestors: Vec<bool>,
        last: bool,
    },
    Separator,
}

impl TreeRow {
    pub fn branch(label: &str, ancestors: &[bool], last: bool) -> Self {
        Self::Branch {
            label: label.into(),
            ancestors: ancestors.to_vec(),
            last,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Root(label) | Self::Expanded(label) | Self::Branch { label, .. } => label,
            Self::Separator => "",
        }
    }

    pub fn prefix(&self) -> String {
        match self {
            Self::Expanded(_) => "▾ ".into(),
            Self::Branch {
                ancestors, last, ..
            } => {
                let mut prefix = String::new();
                for continues in ancestors {
                    prefix.push_str(if *continues { "│  " } else { "   " });
                }
                prefix.push_str(if *last { "└─" } else { "├─" });
                prefix
            }
            _ => String::new(),
        }
    }
}
