/// As much of JSON as our reference uses. Its whole numbers can be longer than
/// most readers of JSON take.
#[derive(Debug)]
pub(crate) enum Json {
    Number(i128),
    Text(String),
    List(Vec<Self>),
    Fields(Vec<(String, Self)>),
}

impl Json {
    pub(crate) fn read(mut text: &str) -> Option<Self> {
        Self::value(&mut text).filter(|_| text.trim().is_empty())
    }

    fn value(text: &mut &str) -> Option<Self> {
        *text = text.trim_start();
        let first = text.chars().next()?;
        if first == '"' {
            let (inside, rest) = text.strip_prefix('"')?.split_once('"')?;
            *text = rest;
            return Some(Self::Text(inside.into()));
        }
        if first == '[' {
            return Some(Self::List(Self::items(text, ['[', ']'], Self::value)?));
        }
        if first == '{' {
            let field = |text: &mut &str| {
                let Self::Text(name) = Self::value(text)? else {
                    return None;
                };
                *text = text.trim_start().strip_prefix(':')?;
                Some((name, Self::value(text)?))
            };
            return Some(Self::Fields(Self::items(text, ['{', '}'], field)?));
        }
        let end = text.find(|c: char| c != '-' && !c.is_ascii_digit());
        let (digits, rest) = text.split_at(end.unwrap_or(text.len()));
        *text = rest;
        Some(Self::Number(digits.parse().ok()?))
    }

    fn items<T>(
        text: &mut &str,
        [open, close]: [char; 2],
        item: impl Fn(&mut &str) -> Option<T>,
    ) -> Option<Vec<T>> {
        *text = text.strip_prefix(open)?.trim_start();
        let mut items = vec![];
        while !text.starts_with(close) {
            items.push(item(text)?);
            *text = text.trim_start();
            *text = text.strip_prefix(',').unwrap_or(text).trim_start();
        }
        *text = text.strip_prefix(close)?;
        Some(items)
    }

    /// A field that has to be there.
    pub(crate) fn get(&self, name: &str) -> &Self {
        let field = match self {
            Self::Fields(fields) => fields.iter().find(|(field, _)| field == name),
            _ => None,
        };
        &field.expect("a field that the reference writes").1
    }

    pub(crate) fn number(&self) -> i128 {
        let number = match self {
            Self::Number(number) => Some(*number),
            _ => None,
        };
        number.expect("a number")
    }

    pub(crate) fn list(&self) -> &[Self] {
        let list = match self {
            Self::List(items) => Some(items),
            _ => None,
        };
        list.expect("a list")
    }

    pub(crate) fn numbers(&self) -> Vec<i128> {
        self.list().iter().map(Self::number).collect()
    }
}
