#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    New,
    Update,
    Configured,
}
#[derive(Clone, Copy)]
pub struct Identity<'a> {
    pub id: &'a str,
    pub path: &'a str,
    pub uwp: bool,
    pub package: &'a str,
    pub aumid: &'a str,
}

pub fn classify<'a>(candidate: Identity<'_>, current: impl Iterator<Item = Identity<'a>>) -> Match {
    fn same(a: &str, b: &str) -> bool {
        a.trim().eq_ignore_ascii_case(b.trim())
    }
    let mut duplicate = false;
    for item in current {
        let same_path = same(item.path, candidate.path);
        let same_package = same(item.package, candidate.package);
        if candidate.id == item.id {
            return if same_path
                && same_package
                && candidate.uwp == item.uwp
                && same(item.aumid, candidate.aumid)
            {
                Match::Configured
            } else {
                Match::Update
            };
        }
        duplicate |= (!candidate.package.is_empty() && same_package)
            || (!candidate.path.is_empty() && same_path);
    }
    if duplicate {
        Match::Configured
    } else {
        Match::New
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_id_wins_over_duplicate_path() {
        let a = Identity {
            id: "a",
            path: "App.exe",
            uwp: false,
            package: "",
            aumid: "",
        };
        let b = Identity {
            id: "b",
            path: "app.EXE",
            ..a
        };
        assert_eq!(classify(a, [b].into_iter()), Match::Configured);
        assert_eq!(
            classify(a, [b, Identity { path: "other", ..a }].into_iter()),
            Match::Update
        );
        assert_eq!(classify(a, std::iter::empty()), Match::New);
    }
}
