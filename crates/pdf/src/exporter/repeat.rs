//! A table's header rows drawn again where the table goes on, on a later page or in the next
//! column (#12973): the copies are pagination artifacts (PDF 32000-1, 14.8.2.2), so each header
//! cell's content is in the structure once. Where the rows after a copy become a `Table` of their
//! own (#8928), that copy is its header row and stays content.

use super::{DocPath, Exporter, HashMap, Page, Placed, StoryRef};
use wordcraft_doc::PartKind;

/// One item of a header row: lines of a paragraph, or an object of it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Piece {
    Lines(usize),
    Object(usize),
}

pub(crate) type HeaderItem = (StoryRef, DocPath, Piece);

/// A header-row item as last drawn as content.
pub(crate) struct Drawn {
    /// The page ([`super::TagEntry::at`]) it was drawn on.
    page: usize,
    /// Its link rectangles' targets and `Link` groups, in the order drawn.
    links: Vec<(String, (usize, usize))>,
}

#[derive(Default)]
pub(crate) struct Repeats {
    drawn: HashMap<HeaderItem, Drawn>,
    /// Per table, the page its header rows were last drawn again on and whether they stayed
    /// content there.
    decided: HashMap<(StoryRef, DocPath), (usize, bool)>,
    /// Where the last link outside any paragraph on an earlier page is read.
    pub(crate) loose_link: Option<(usize, usize)>,
}

/// What a header-row item is where it is drawn.
pub(crate) enum Repeat {
    /// The row as first drawn, or a copy that is content like it: then `part` is the index in the
    /// item's path of the table that starts a new part with it ([`super::TagEntry::part`]).
    Content { part: Option<usize> },
    /// A copy of a row the structure already holds.
    Artifact,
}

impl Exporter<'_> {
    /// `it` as an item of a header row, with the index in its path of the outermost table whose
    /// header row holds it: the one that draws it again.
    pub(super) fn header_item(&self, it: &Placed) -> Option<(HeaderItem, usize)> {
        let (story, path, piece) = match it {
            Placed::Lines { story, path, l0, .. } => (*story, path, Piece::Lines(*l0)),
            Placed::Image { story, path, off, .. } | Placed::Graphic { story, path, off, .. } => (*story, path, Piece::Object(*off)),
            _ => return None,
        };
        // A text box's section is per page, so a table in it is never joined across pages.
        if matches!(story, StoryRef::Part(id) if self.doc.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox)) {
            return None;
        }
        // A cell's path: block, row, cell, block.
        let k = (0..path.0.len().saturating_sub(3)).step_by(3).find(|&k| {
            let (Some(table), Some(&row)) = (path.0.get(..=k), path.0.get(k + 1)) else { return false };
            let headers = self.doc.table(story, &DocPath(table.to_vec())).map_or(0, |t| t.rows.iter().take_while(|r| r.props.header).count());
            (row as usize) < headers
        })?;
        Some(((story, path.clone(), piece), k))
    }

    /// Whether the header-row item `key`, item `index` of `page`, is a copy to leave out of the
    /// structure; its own links start at `first_link`. It stays content where the tree builder starts a new `Table` at it, which it
    /// does when something was read since the table's earlier rows (`insert_into_nodes`); when in
    /// doubt it stays content and starts a new part itself.
    pub(super) fn repeat(&mut self, key: &HeaderItem, k: usize, (page, index): (&Page, usize), first_link: usize) -> Repeat {
        let here = self.at.0;
        let Some(drawn) = self.repeats.drawn.get(key) else { return Repeat::Content { part: None } };
        // Again on the same page: the next column's copy.
        if drawn.page == here {
            return Repeat::Artifact;
        }
        let Some(path) = key.1.0.get(..=k) else { return Repeat::Content { part: None } };
        let table = (key.0, DocPath(path.to_vec()));
        let kept = match self.repeats.decided.get(&table) {
            Some(&(page, kept)) if page == here => kept,
            _ => {
                let kept = read_out_of_place(page, index)
                    || (0..=k).step_by(3).any(|a| path.get(..=a).is_some_and(|t| self.read_since(key.0, t, first_link)));
                self.repeats.decided.insert(table, (here, kept));
                kept
            }
        };
        if kept { Repeat::Content { part: Some(k) } } else { Repeat::Artifact }
    }

    /// Whether anything was read after the rows of `table` on earlier pages that the tree builder
    /// puts beside the table, not in it.
    fn read_since(&self, story: StoryRef, table: &[u32], first_link: usize) -> bool {
        let inside = |source: &Option<(StoryRef, DocPath)>| source.as_ref().is_some_and(|(s, p)| *s == story && p.0.starts_with(table));
        // Entries with a source are in page order, so the search stops at the page before the
        // table's last rows.
        let mut last: Option<(usize, usize)> = None;
        for e in self.tags.iter().rev() {
            if e.source.is_some() && last.is_some_and(|l| e.at.0 < l.0) {
                break;
            }
            if e.at.0 < self.at.0 && inside(&e.source) {
                last = Some(last.map_or(e.at, |l| l.max(e.at)));
            }
        }
        // No earlier rows: nothing to be split from.
        let Some(last) = last else { return false };
        let root = table.len() == 1;
        let holder = table.get(..table.len() - 1).unwrap_or_default();
        let beside = |source: &Option<(StoryRef, DocPath)>| match source {
            None => root,
            // A text box's section: at the root or in its anchor's cell.
            Some((StoryRef::Part(id), _)) if self.doc.parts.get(id).is_some_and(|p| p.kind == PartKind::TextBox) => true,
            Some((s, p)) => !inside(source) && (root || (*s == story && p.0.starts_with(holder))),
        };
        let entries = self.tags.iter().rev().take_while(|e| e.source.is_none() || e.at.0 >= last.0);
        entries.into_iter().any(|e| e.at >= last && e.at <= self.at && beside(&e.source))
            // Links outside any paragraph get their own `Link` at the root when the sheet is done.
            || (root && (self.repeats.loose_link.is_some_and(|at| at >= last) || self.links.iter().take(first_link).any(|l| l.tag.is_none() && l.at <= self.at)))
    }

    /// Draw a header-row item as content: remember it and the links it drew from `first_link` on.
    pub(super) fn header_drawn(&mut self, key: HeaderItem, first_link: usize) {
        let links = self.links.iter().skip(first_link).filter_map(|l| Some((l.target.clone(), l.tag?))).collect();
        self.repeats.drawn.insert(key, Drawn { page: self.at.0, links });
    }

    /// Give the links a copy drew from `first_link` on the `Link` of the same link in the row
    /// that is content, so each copy's annotation is one more object of that `Link`: it can be
    /// clicked and is no second link in the structure. A link with none there is not written.
    pub(super) fn link_copy(&mut self, key: &HeaderItem, first_link: usize) {
        let content = self.repeats.drawn.get(key).map_or(&[][..], |d| &d.links);
        let mut next = 0;
        for link in self.links.iter_mut().skip(first_link) {
            let same = content.iter().enumerate().skip(next).find(|(_, (target, _))| *target == link.target);
            link.tag = same.map(|(i, (_, tag))| {
                next = i + 1;
                *tag
            });
        }
        let mut i = 0;
        self.links.retain(|l| {
            i += 1;
            i <= first_link || l.tag.is_some()
        });
    }

    /// At the end of a page: where its links outside any paragraph are read.
    pub(super) fn note_loose_links(&mut self) {
        let last = self.links.iter().filter(|l| l.tag.is_none()).map(|l| l.at).max();
        self.repeats.loose_link = self.repeats.loose_link.max(last);
    }
}

/// Whether an item drawn after item `index` of `page` is read before it (a floating object in
/// front of the text): its structure entry is not there yet to be seen.
fn read_out_of_place(page: &Page, index: usize) -> bool {
    let place = |i: usize| page.reading.get(i).copied().unwrap_or(i);
    let tagged = |it: &Placed| match it {
        Placed::Lines { .. } | Placed::Image { .. } | Placed::Graphic { .. } => true,
        Placed::Shape { alt, .. } => !alt.is_empty(),
        _ => false,
    };
    page.items.iter().enumerate().skip(index + 1).any(|(i, it)| place(i) < place(index) && tagged(it))
}
