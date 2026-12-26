//! Finds the rules for every element of a page, and makes its style out of them.

use super::apply::Applier;
use super::color::Color;
use super::hints;
use super::media::Window;
use super::names::Property;
use super::select::{self, Bits, Key, Part, Selector, States};
use super::sheet::{Line, Sheet, lines};
use super::style::{Display, Named, Side, Style};
use super::token::Token;
use super::values::Measure;
use crate::pages::tree::{Atom, Content, Element, Id, TOP, Tree};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// Whose rules these are. Later ones are more important.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    Browser,
    Page,
}

/// Which sheet, rule and selector.
struct Entry {
    sheet: u32,
    rule: u32,
    selector: u32,
    layer: u16,
    origin: Origin,
}

/// All rules of a page, sorted so that the ones for an element are easy to find.
#[derive(Default)]
pub struct Rules {
    sheets: Vec<Arc<Sheet>>,
    entries: Vec<Entry>,
    keys: BTreeMap<Key, Vec<u32>>,
    /// Those that could be for anything.
    others: Vec<u32>,
}

/// A sheet with where it comes from, and the layer that all of it is in.
#[derive(Clone)]
pub struct Source {
    pub sheet: Arc<Sheet>,
    pub origin: Origin,
    pub layer: Option<Arc<str>>,
}

const NO_LAYER: u16 = u16::MAX;

impl Rules {
    /// Takes the rules that count in this window.
    pub fn new(sources: &[Source], window: &Window) -> Self {
        let mut rules = Self::default();
        let ranks = layer_ranks(sources);
        for (source, ranks) in sources.iter().zip(ranks) {
            let sheet = &source.sheet;
            for (place, rule) in sheet.rules.iter().enumerate() {
                if !rule.conditions.iter().all(|one| one.fits(window)) {
                    continue;
                }
                let layer = match rule.layer {
                    Some(layer) => ranks[layer + 1],
                    None => ranks[0],
                };
                for (selector, what) in rule.selectors.iter().enumerate() {
                    let entry = rules.entries.len() as u32;
                    rules.entries.push(Entry {
                        sheet: rules.sheets.len() as u32,
                        rule: place as u32,
                        selector: selector as u32,
                        layer,
                        origin: source.origin,
                    });
                    match what.key() {
                        Some(key) => rules.keys.entry(key).or_default().push(entry),
                        None => rules.others.push(entry),
                    }
                }
            }
            rules.sheets.push(sheet.clone());
        }
        rules
    }

    /// The rules that could be for an element.
    fn entries_for(&self, element: &Element) -> impl Iterator<Item = u32> {
        let keys = [Key::Id(element.id), Key::Name(element.name)];
        let classes = element.classes.iter().map(|&class| Key::Class(class));
        let lists = keys.into_iter().chain(classes);
        let lists = lists.filter_map(|key| self.keys.get(&key));
        lists.chain([&self.others]).flatten().copied()
    }

    fn selector(&self, place: u32) -> (&Entry, &Selector) {
        let entry = &self.entries[place as usize];
        let sheet = &self.sheets[entry.sheet as usize];
        let rule = &sheet.rules[entry.rule as usize];
        (entry, &rule.selectors[entry.selector as usize])
    }

    fn end_of(&self, name: Atom) -> Option<&[Line]> {
        let sheets = self.sheets.iter().rev();
        let mut ends = sheets.flat_map(|sheet| sheet.ends.iter().rev());
        ends.find(|(end, _)| *end == name)
            .map(|(_, lines)| lines.as_slice())
    }
}

/// The rules of the browser, those of the page, and those of the parts of it that have
/// their own.
#[derive(Default)]
pub struct Scopes {
    list: Vec<Rules>,
    /// Which rules the nodes in each document or fragment have.
    places: BTreeMap<Id, u16>,
}

impl Scopes {
    pub fn new<'a>(
        own: &[Source],
        scopes: impl Iterator<Item = (Id, &'a Vec<Source>)>,
        window: &Window,
    ) -> Self {
        let mut all = Self::default();
        all.list.push(Rules::new(own, window));
        for (top, sources) in scopes {
            if !sources.is_empty() && all.list.len() < usize::from(u16::MAX) {
                all.places.insert(top, all.list.len() as u16);
                all.list.push(Rules::new(sources, window));
            }
        }
        all
    }
}

/// The rules of the browser, which are for every element.
const BROWSER: u16 = 0;

/// How important each layer is, for each sheet: first for what is in no layer of
/// it, then for its layers.
fn layer_ranks(sources: &[Source]) -> Vec<Vec<u16>> {
    // All names in the order in which they come first.
    let mut names: Vec<&str> = Vec::new();
    let whole: Vec<Vec<alloc::string::String>> = sources
        .iter()
        .map(|source| {
            let outer = source.layer.as_deref();
            let own = source.sheet.layers.iter().map(|name| match outer {
                Some(outer) => alloc::format!("{outer}.{name}"),
                None => name.as_ref().into(),
            });
            let first = outer.unwrap_or("").into();
            core::iter::once(first).chain(own).collect()
        })
        .collect();
    for name in whole.iter().flatten() {
        // The ones around it are there first.
        for (end, _) in name.match_indices('.').chain([(name.len(), "")]) {
            let name = &name[..end];
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    let place = |name: &str| names.iter().position(|known| *known == name);
    // Rules right in a layer come after the ones in layers of it.
    let key = |name: &str| -> Vec<usize> {
        let ends = name.match_indices('.').chain([(name.len(), "")]);
        let mut key: Vec<usize> = ends.filter_map(|(end, _)| place(&name[..end])).collect();
        key.push(usize::MAX);
        key
    };
    let mut keys: Vec<Vec<usize>> = names.iter().map(|name| key(name)).collect();
    keys.sort();
    let rank = |name: &alloc::string::String| match name.as_str() {
        "" => NO_LAYER,
        name => keys.binary_search(&key(name)).unwrap_or(0) as u16,
    };
    whole
        .iter()
        .map(|names| names.iter().map(rank).collect())
        .collect()
}

/// The styles of a page.
#[derive(Default)]
pub struct Styles {
    /// For each node. Text and what cannot be seen has none.
    pub all: Vec<Option<Arc<Style>>>,
    /// What is written before and after elements, and hints in fields.
    pub parts: BTreeMap<(Id, u8), Arc<Style>>,
}

impl Styles {
    pub fn get(&self, id: Id) -> Option<&Arc<Style>> {
        self.all.get(id)?.as_ref()
    }

    pub fn part(&self, id: Id, part: Part) -> Option<&Arc<Style>> {
        self.parts.get(&(id, part as u8))
    }
}

/// How rules and an element belong together.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// They are in the same document or fragment.
    Own,
    /// The rules are in what the element shows.
    Host,
    /// The element goes into a slot there.
    Given,
}

/// Works out the styles of a page from the top down.
pub struct Cascade<'a> {
    pub tree: &'a Tree,
    pub rules: &'a Scopes,
    pub states: &'a States,
    pub window: Window,
    pub root_size: f32,
    styles: Styles,
    /// The last few styles, as things next to each other often look the same.
    recent: Vec<Recent>,
}

struct Recent {
    around: Arc<Style>,
    entries: Vec<Place>,
    style: Arc<Style>,
}

/// A matching rule, with everything that decides which one wins.
type Match = (Origin, u8, u16, u32, u32);
/// Which rules, and which of them.
type Place = (u16, u32);

impl<'a> Cascade<'a> {
    pub fn new(tree: &'a Tree, rules: &'a Scopes, states: &'a States, window: Window) -> Self {
        let styles = Styles {
            all: alloc::vec![None; tree.nodes.len()],
            parts: BTreeMap::new(),
        };
        Self {
            tree,
            rules,
            states,
            window,
            root_size: 16.0,
            styles,
            recent: Vec::new(),
        }
    }

    pub fn run(mut self) -> Styles {
        let top = Arc::new(Style::default());
        // The nodes that are still to do, with what is around them.
        let mut todo: Vec<(Id, Arc<Style>, Bits, Option<u16>)> = Vec::new();
        let tree = self.tree;
        let scope_of = |id: Id| self.rules.places.get(&id).copied();
        let scope = scope_of(TOP);
        todo.extend(
            tree.children(TOP)
                .map(|id| (id, top.clone(), [0; 4], scope)),
        );
        while let Some((id, around, names, scope)) = todo.pop() {
            let Content::Element(element) = &tree.nodes[id].content else {
                continue;
            };
            let style = self.element(id, &around, &names, scope);
            if style.display != Display::None {
                let mut names = names;
                select::add_names(&mut names, element);
                for child in tree.shown(id) {
                    let scope = if tree.nodes[child].parent == Some(id) {
                        scope
                    } else {
                        scope_of(tree.top_of(child))
                    };
                    todo.push((child, style.clone(), names, scope));
                }
            }
            self.styles.all[id] = Some(style);
        }
        self.styles
    }

    /// Finds the rules for an element, sorted by which part of it they are for.
    fn matches(&self, id: Id, names: &Bits, scope: Option<u16>) -> [Vec<(Match, Place)>; 4] {
        let mut found: [Vec<(Match, Place)>; 4] = Default::default();
        let tree = self.tree;
        let Some(element) = tree.element(id) else {
            return found;
        };
        // What an element shows in place of its children can have rules for it, and
        // for the children.
        let shown = |id: Id| {
            let own = tree.nodes[id].own?;
            self.rules.places.get(&own).copied()
        };
        let around = tree.nodes[id].parent.and_then(shown);
        let scopes = [
            (Some(BROWSER), 0, How::Own),
            (scope, 2, How::Own),
            (shown(id), 1, How::Host),
            (around, 1, How::Given),
        ];
        for (scope, rank, how) in scopes {
            let Some(scope) = scope else {
                continue;
            };
            let rules = &self.rules.list[usize::from(scope)];
            for place in rules.entries_for(element) {
                let (entry, selector) = rules.selector(place);
                let part = match selector.part {
                    Part::Given if how == How::Given => 0,
                    _ if how == How::Given => continue,
                    Part::Whole => 0,
                    Part::Before => 1,
                    Part::After => 2,
                    Part::Placeholder => 3,
                    Part::Given | Part::Other => continue,
                };
                if selector.is_for_host() == (how == How::Host)
                    && selector.fits(tree, id, names, self.states)
                {
                    let key = (entry.origin, rank, entry.layer, selector.weight, place);
                    found[part].push((key, (scope, place)));
                }
            }
        }
        for list in &mut found {
            list.sort_unstable();
            list.dedup();
        }
        found
    }

    fn element(
        &mut self,
        id: Id,
        around: &Arc<Style>,
        names: &Bits,
        scope: Option<u16>,
    ) -> Arc<Style> {
        let tree = self.tree;
        let [whole, before, after, hint] = self.matches(id, names, scope);
        let is_root = tree.nodes[id].parent == Some(TOP);
        let hints = hints::lines(tree, id);
        let attribute = tree.element(id).and_then(|element| element.get("style"));
        let attribute = attribute.map(|text| lines(text, None)).unwrap_or_default();
        let entries: Vec<Place> = whole.iter().map(|&(_, place)| place).collect();
        let can_share = hints.is_empty() && attribute.is_empty() && !is_root;
        let known = self.recent.iter().find(|recent| {
            can_share && Arc::ptr_eq(&recent.around, around) && recent.entries == entries
        });
        let style = match known {
            Some(recent) => recent.style.clone(),
            None => {
                let style = Arc::new(self.compute(&whole, &hints, &attribute, around, is_root));
                if can_share {
                    if self.recent.len() >= 12 {
                        self.recent.remove(0);
                    }
                    self.recent.push(Recent {
                        around: around.clone(),
                        entries,
                        style: style.clone(),
                    });
                }
                style
            }
        };
        if is_root {
            self.root_size = style.text.size;
        }
        if style.display != Display::None {
            for (part, found) in [
                (Part::Before, before),
                (Part::After, after),
                (Part::Placeholder, hint),
            ] {
                if found.is_empty() {
                    continue;
                }
                let own = self.compute(&found, &[], &[], &style, false);
                let is_there = own.content.is_some() || part == Part::Placeholder;
                if is_there && own.display != Display::None {
                    self.styles.parts.insert((id, part as u8), Arc::new(own));
                }
            }
        }
        style
    }

    fn compute(
        &self,
        found: &[(Match, Place)],
        hints: &[Line],
        attribute: &[Line],
        around: &Arc<Style>,
        is_root: bool,
    ) -> Style {
        let mut style = Style::within(&around.text);
        let lines_of = |(scope, place): Place| {
            let rules = &self.rules.list[usize::from(scope)];
            let entry = &rules.entries[place as usize];
            let sheet = &rules.sheets[entry.sheet as usize];
            sheet.lines(&sheet.rules[entry.rule as usize]).iter()
        };
        let page = found.partition_point(|((origin, ..), _)| *origin == Origin::Browser);
        // From the least to the most important ones.
        let browser = found[..page].iter().flat_map(|&(_, place)| lines_of(place));
        let own = found[page..].iter().flat_map(|&(_, place)| lines_of(place));
        let mut all: Vec<&Line> = browser
            .chain(hints)
            .chain(own)
            .chain(attribute)
            .filter(|line| !line.is_important)
            .collect();
        // With these, the first layers win.
        let mut important: Vec<&(Match, Place)> = found.iter().collect();
        important.sort_by_key(|((origin, rank, layer, weight, place), _)| {
            (
                core::cmp::Reverse((*origin, *rank, *layer)),
                *weight,
                *place,
            )
        });
        let is_important = |line: &&Line| line.is_important;
        all.extend(
            important
                .into_iter()
                .flat_map(|&(_, place)| lines_of(place))
                .filter(is_important),
        );
        all.extend(attribute.iter().filter(is_important));
        style.text.named = named(&all, around.text.named.as_ref());
        self.apply_all(&mut style, around, &all, is_root);
        // What moves is shown the way that it is at the end.
        let (name, stays) = style.animation;
        if stays
            && let Some(end) = self
                .rules
                .list
                .iter()
                .rev()
                .find_map(|rules| rules.end_of(name))
        {
            let end: Vec<&Line> = end.iter().collect();
            self.apply_all(&mut style, around, &end, is_root);
        }
        fix(&mut style, around, is_root);
        style
    }

    fn apply_all(&self, style: &mut Style, around: &Style, all: &[&Line], is_root: bool) {
        let named = style.text.named.clone();
        let window = (self.window.width as f32, self.window.height as f32);
        let mut measure = Measure {
            em: around.text.size,
            rem: self.root_size,
            line: around.text.line_exact(),
            window,
        };
        // Sizes of text come first, as lengths can count in them. The colors that
        // others use come next.
        let last_font = all.iter().rposition(|line| line.property == Property::Font);
        let stage = |place: usize, property: Property| match property {
            Property::Named(_) => 4,
            Property::Font
            | Property::FontSize
            | Property::FontFamily
            | Property::FontStyle
            | Property::FontWeight
            | Property::ColorScheme => 0,
            Property::LineHeight if last_font.is_some_and(|last| place < last) => 4,
            Property::LineHeight | Property::Color => 1,
            // Everything goes back first.
            Property::All => 0,
            _ => 2,
        };
        for now in 0..3 {
            if now == 1 {
                if is_root {
                    measure.rem = style.text.size;
                }
                measure.em = style.text.size;
            }
            if now == 2 {
                measure.line = style.text.line_exact();
            }
            for (place, line) in all.iter().enumerate() {
                if stage(place, line.property) != now {
                    continue;
                }
                let filled;
                let value = if line.has_names {
                    let mut budget = MOST_TOKENS;
                    let Some(value) = fill(&line.value, &|name| get(&named, name), &mut budget)
                    else {
                        continue;
                    };
                    filled = value;
                    &filled[..]
                } else {
                    &line.value[..]
                };
                if line.property == Property::ColorScheme {
                    self.scheme(style, value, is_root);
                    continue;
                }
                let mut applier = Applier {
                    style,
                    around,
                    measure,
                };
                applier.apply(line.property, value);
            }
        }
    }

    /// Pages can say that they know how to be dark.
    fn scheme(&self, style: &mut Style, value: &[Token], is_root: bool) {
        let has = |word: &str| value.iter().any(|token| token.is_word(word));
        let is_dark = has("dark") && (self.window.is_dark || !has("light"));
        if is_dark != style.text.is_dark {
            style.text.is_dark = is_dark;
            if is_root {
                let color = if is_dark { 0xE8EAED } else { 0 };
                style.text.color = Color::solid(color);
            }
        }
    }
}

fn get(named: &Option<Arc<Named>>, name: Atom) -> Option<Arc<[Token]>> {
    named.as_ref()?.get(name).cloned()
}

/// Values that get longer than this make no sense.
const MOST_TOKENS: usize = 4000;

/// Puts the values with names in their places. Gives nothing if one is missing.
fn fill(
    tokens: &[Token],
    find: &dyn Fn(Atom) -> Option<Arc<[Token]>>,
    budget: &mut usize,
) -> Option<Vec<Token>> {
    let mut result = Vec::with_capacity(tokens.len());
    for token in tokens {
        *budget = budget.checked_sub(1)?;
        match token {
            Token::Function(name, content) if matches!(&**name, "var" | "env") => {
                let Some(Token::Word(wanted)) = content.first() else {
                    return None;
                };
                let found = if &**name == "var" {
                    find(crate::pages::tree::atom(wanted))
                } else {
                    None
                };
                if let Some(found) = found {
                    *budget = budget.checked_sub(found.len())?;
                    result.extend(found.iter().cloned());
                } else if content.get(1).is_some_and(|token| token.is_mark(',')) {
                    result.extend(fill(&content[2..], find, budget)?);
                } else if &**name == "env" {
                    result.push(Token::Number(0.0));
                } else {
                    return None;
                }
            }
            Token::Function(name, content) => {
                result.push(Token::Function(name.clone(), fill(content, find, budget)?));
            }
            Token::Block(kind, content) => {
                result.push(Token::Block(*kind, fill(content, find, budget)?));
            }
            _ => result.push(token.clone()),
        }
    }
    Some(result)
}

/// Collects the values with names. Most elements have none of their own.
fn named(all: &[&Line], around: Option<&Arc<Named>>) -> Option<Arc<Named>> {
    let mut own: BTreeMap<Atom, &Line> = BTreeMap::new();
    for line in all {
        if let Property::Named(name) = line.property {
            own.insert(name, line);
        }
    }
    if own.is_empty() {
        return around.cloned();
    }
    fn find(
        name: Atom,
        own: &BTreeMap<Atom, &Line>,
        around: Option<&Arc<Named>>,
        depth: usize,
    ) -> Option<Arc<[Token]>> {
        let outer = || around?.get(name).cloned();
        let Some(line) = own.get(&name) else {
            return outer();
        };
        match &line.value[..] {
            [token] if token.is_word("inherit") || token.is_word("unset") => return outer(),
            [token] if token.is_word("initial") => return None,
            _ => {}
        }
        if !line.has_names {
            return Some(line.value.clone());
        }
        // A value that needs itself never ends.
        if depth > 12 {
            return None;
        }
        let mut budget = MOST_TOKENS;
        let find = |name| find(name, own, around, depth + 1);
        Some(fill(&line.value, &find, &mut budget)?.into())
    }
    let values = own
        .keys()
        .filter_map(|&name| Some((name, find(name, &own, around, 0)?)))
        .collect();
    Some(Arc::new(Named {
        own: values,
        around: around.cloned(),
    }))
}

/// Things that follow from others.
fn fix(style: &mut Style, around: &Style, is_root: bool) {
    if style.most_lines.is_some() && style.display == Display::Flex {
        // This old way to cut text is no real flex box.
        style.display = Display::FlowRoot;
    }
    let is_item = matches!(
        around.display,
        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
    );
    if is_item {
        style.float = Side::None;
    }
    if style.is_loose() {
        style.float = Side::None;
    }
    if is_item || is_root || style.is_loose() || style.float != Side::None {
        style.display = style.display.as_block();
    }
}
