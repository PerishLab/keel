use super::*;
use crate::adapt::Error;
use crate::ddl;
use crate::life::{Cell, Row};
use std::collections::BTreeMap;
pub fn digest(tree: &Tree) -> String {
    let unit = tree.from().to_ascii_lowercase();
    let mut out = match tree.slice() {
        Slice::Live => format!("from {unit} slice live"),
    };
    for (i, pred) in tree.preds().iter().enumerate() {
        if i == 0 {
            out.push_str(" where ");
        } else {
            out.push_str(" and ");
        }
        spell(&mut out, pred);
    }
    for bond in tree.links() {
        out.push_str(" link ");
        out.push_str(bond);
    }
    if !tree.sorts().is_empty() {
        out.push_str(" order by ");
        for (i, sort) in tree.sorts().iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(sort.field());
            out.push(' ');
            out.push_str(match sort.rank() {
                Rank::Asc => "asc",
                Rank::Desc => "desc",
            });
        }
    }
    if let Some(n) = tree.limit() {
        out.push_str(" limit ");
        out.push_str(&n.to_string());
    }
    if let Some(id) = tree.after() {
        out.push_str(" after \"");
        out.push_str(&id.to_string());
        out.push('"');
    }
    if tree.tally() {
        out.push_str(" count");
    }
    out
}
pub fn shape(tree: &Tree) -> String {
    let unit = tree.from().to_ascii_lowercase();
    let mut out = match tree.slice() {
        Slice::Live => format!("from {unit} slice live"),
    };
    for (i, pred) in tree.preds().iter().enumerate() {
        out.push_str(if i == 0 { " where " } else { " and " });
        shaped(&mut out, pred);
    }
    for bond in tree.links() {
        out.push_str(" link ");
        out.push_str(bond);
    }
    if !tree.sorts().is_empty() {
        out.push_str(" order by ");
        for (i, sort) in tree.sorts().iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(sort.field());
        }
    }
    out
}
pub(crate) fn shaped(out: &mut String, pred: &Pred) {
    out.push_str(pred.field());
    out.push(' ');
    out.push_str(mark(pred.cmp()));
    if pred.cmp() != Cmp::Some {
        return;
    }
    out.push_str(" (");
    if let Some(nest) = pred.nest() {
        shaped(out, nest);
    }
    out.push(')');
}

pub(crate) fn spell(out: &mut String, pred: &Pred) {
    out.push_str(pred.field());
    out.push(' ');
    if pred.cmp() == Cmp::Null {
        out.push_str("is null");
        return;
    }
    if pred.cmp() == Cmp::In {
        out.push_str("in (");
        for (i, value) in pred.values().iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push('"');
            out.push_str(&escape(value));
            out.push('"');
        }
        out.push(')');
        return;
    }
    if pred.cmp() == Cmp::Has {
        out.push_str("has \"");
        out.push_str(&escape(pred.value()));
        out.push('"');
        return;
    }
    if pred.cmp() == Cmp::Some {
        out.push_str("some (");
        if let Some(nest) = pred.nest() {
            spell(out, nest);
        }
        out.push(')');
        return;
    }
    out.push_str(mark(pred.cmp()));
    out.push_str(" \"");
    out.push_str(&escape(pred.value()));
    out.push('"');
}

pub(crate) fn mark(cmp: Cmp) -> &'static str {
    match cmp {
        Cmp::Eq => "=",
        Cmp::Ne => "!=",
        Cmp::Lt => "<",
        Cmp::Le => "<=",
        Cmp::Gt => ">",
        Cmp::Ge => ">=",
        Cmp::In => "in",
        Cmp::Like => "like",
        Cmp::Null => "is null",
        Cmp::Has => "has",
        Cmp::Some => "some",
    }
}

impl Pred {
    pub(crate) fn hits(&self, got: &Cell) -> bool {
        match got {
            Cell::Text(value) => self.suits(value),
            Cell::Int(value) => self.spans(*value),
            Cell::Bool(value) => self.flags(*value),
        }
    }

    pub(crate) fn finds(&self, cells: &BTreeMap<String, Cell>) -> bool {
        cells.get(self.field()).is_some_and(|got| self.hits(got))
    }

    pub(crate) fn covers(&self, key: Option<i64>, cells: &BTreeMap<String, Cell>) -> bool {
        if matches!(self.cmp(), Cmp::Has | Cmp::Some) {
            return false;
        }
        if self.field() == ddl::KEY {
            if self.cmp() == Cmp::Null {
                return false;
            }
            return key.is_some_and(|key| self.spans(key));
        }
        if self.cmp() == Cmp::Null {
            return !cells.contains_key(self.field());
        }
        self.finds(cells)
    }

    fn suits(&self, got: &str) -> bool {
        match self.cmp() {
            Cmp::Eq => got == self.value(),
            Cmp::Ne => got != self.value(),
            Cmp::Lt => got < self.value(),
            Cmp::Le => got <= self.value(),
            Cmp::Gt => got > self.value(),
            Cmp::Ge => got >= self.value(),
            Cmp::In => self.values().iter().any(|want| want == got),
            Cmp::Like => got.to_lowercase().contains(&self.value().to_lowercase()),
            Cmp::Null | Cmp::Has | Cmp::Some => false,
        }
    }

    fn flags(&self, got: bool) -> bool {
        let want = got.to_string();
        match self.cmp() {
            Cmp::Eq => self.value() == want,
            Cmp::Ne => self.value() != want,
            Cmp::In => self.values().contains(&want),
            _ => false,
        }
    }

    fn spans(&self, got: i64) -> bool {
        match self.cmp() {
            Cmp::Eq => key(self.value()).is_ok_and(|want| want == got),
            Cmp::Ne => key(self.value()).is_ok_and(|want| want != got),
            Cmp::Lt => key(self.value()).is_ok_and(|want| got < want),
            Cmp::Le => key(self.value()).is_ok_and(|want| got <= want),
            Cmp::Gt => key(self.value()).is_ok_and(|want| got > want),
            Cmp::Ge => key(self.value()).is_ok_and(|want| got >= want),
            Cmp::In => self
                .values()
                .iter()
                .any(|want| key(want).is_ok_and(|n| n == got)),
            Cmp::Like | Cmp::Null | Cmp::Has | Cmp::Some => false,
        }
    }
}

pub(crate) fn key(text: &str) -> Result<i64, Error> {
    text.parse::<i64>()
        .map_err(|_| Error::Adapt("id needs integer".into()))
}

pub fn cover(key: Option<i64>, cells: &BTreeMap<String, Cell>, preds: &[Pred]) -> bool {
    preds.iter().all(|pred| pred.covers(key, cells))
}

pub fn bare(tree: &Tree) -> Tree {
    let mut out = tree.clone();
    out.tally = false;
    out
}

pub(crate) fn pass(row: &Row, preds: &[Pred]) -> bool {
    preds.iter().all(|pred| hit(row, pred))
}

pub(crate) fn hit(row: &Row, pred: &Pred) -> bool {
    if matches!(pred.cmp(), Cmp::Has | Cmp::Some) {
        return true;
    }
    pred.covers(Some(row.key()), row.cells())
}

pub(crate) fn order(rows: &mut [Row], sorts: &[Sort]) {
    if sorts.is_empty() {
        rows.sort_by_key(|row| row.key());
        return;
    }
    rows.sort_by(|a, b| {
        for sort in sorts {
            let compared = grade(
                &cell(a, sort.field()),
                &cell(b, sort.field()),
                sort.rank() == Rank::Desc,
            );
            if compared != std::cmp::Ordering::Equal {
                return compared;
            }
        }
        a.key().cmp(&b.key())
    });
}

pub(crate) fn grade(left: &Cell, right: &Cell, desc: bool) -> std::cmp::Ordering {
    if desc {
        right.cmp(left)
    } else {
        left.cmp(right)
    }
}

pub(crate) fn page(rows: &mut Vec<Row>, after: Option<i64>, limit: Option<usize>) {
    if let Some(id) = after {
        past(rows, id);
    }
    if let Some(n) = limit {
        rows.truncate(n);
    }
}

pub(crate) fn past(rows: &mut Vec<Row>, id: i64) {
    match rows.iter().position(|row| row.key() == id) {
        Some(i) => {
            rows.drain(0..=i);
        }
        None => rows.clear(),
    }
}

pub(crate) fn cell(row: &Row, field: &str) -> Cell {
    if field == ddl::KEY {
        return Cell::Int(row.key());
    }
    row.cells()
        .get(field)
        .cloned()
        .unwrap_or(Cell::Text(String::new()))
}

pub(crate) fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}
