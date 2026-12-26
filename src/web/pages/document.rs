//! A page with everything that belongs to it: its tree, its styles, its forms and
//! where its pictures are.

use super::address::Address;
use super::fetch::{self, Purpose};
use super::form::{self, Field, Form};
use super::load::STACK;
use super::parse;
use super::tree::{Id, TOP, Tree, atom};
use crate::css::cascade::{Origin, Scopes, Source};
use crate::css::media::Window;
use crate::css::sheet::Sheet;
use crate::css::{BARE, DEFAULT, QUIRKS};
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use uno::threads::{self, Thread};

/// How many sheets load at the same time, and how many a page can have.
const MOST_AT_ONCE: usize = 6;
const MOST_SHEETS: usize = 60;
/// How often sheets can ask for others.
const DEEPEST: usize = 4;

pub struct Document {
    pub tree: Tree,
    pub title: String,
    /// Where the page is from.
    address: Address,
    /// What the addresses on the page are relative to.
    pub base: Address,
    /// The sheets of the browser for this page.
    own: Vec<Source>,
    /// Those of the page, and of every fragment that has its own.
    scopes: BTreeMap<Id, Vec<Source>>,
    /// What came out of each element with styles.
    styled: BTreeMap<Id, Styled>,
    /// The rules of sheets that scripts changed.
    pub changed: BTreeMap<Id, Vec<String>>,
    /// More sheets that scripts give to the page or to fragments.
    pub adopted: BTreeMap<Id, Vec<Arc<str>>>,
    /// Sheets that were read before, by their texts.
    known: BTreeMap<u64, Arc<Sheet>>,
    pub forms: Vec<Form>,
    pub fields: Vec<Field>,
    /// Which of the fields belongs to an element.
    places: BTreeMap<Id, usize>,
    owners: Vec<(Id, Id)>,
    /// The addresses of the pictures that elements show.
    pub images: BTreeMap<Id, Arc<str>>,
    /// The version of the tree that all of this is about.
    seen: u64,
}

/// The styles of one element, or that they still have to come.
struct Styled {
    /// What it is about: the text or the address, as a number.
    key: u64,
    sources: Vec<Source>,
}

/// The sheets of an element that load on their own.
pub struct SheetThread {
    pub node: Id,
    key: u64,
    thread: Thread<Moved>,
}

/// Sheets on their way out of a thread.
struct Moved(Vec<Source>);
// SAFETY: What cannot go to another thread are the lines of sheets that get read when
// they are needed. The thread that has read the sheets keeps nothing of them, so all
// of it moves together.
unsafe impl Send for Moved {}

// SAFETY: As above, the thread that makes a page keeps nothing of it.
unsafe impl Send for Document {}

/// A sheet that is not here yet.
struct Wanted {
    address: Address,
    media: Option<String>,
}

enum Part {
    Here(Sheet, Option<String>),
    There(Wanted),
}

/// The styles that an element wants.
struct Wish {
    node: Id,
    key: u64,
    what: What,
}

enum What {
    Text(String, Option<String>),
    Address(Wanted),
}

impl Wish {
    fn part(self, base: &Address) -> Part {
        match self.what {
            What::Text(text, media) => Part::Here(Sheet::read(&text, Some(base)), media),
            What::Address(wanted) => Part::There(wanted),
        }
    }
}

impl Document {
    /// Reads a page, and gets its style sheets.
    pub fn new(text: &str, address: &Address) -> Self {
        let mut document = Self::read(text, address);
        let wishes = document.style_wishes();
        let keys: Vec<(Id, u64)> = wishes.iter().map(|wish| (wish.node, wish.key)).collect();
        let base = &document.base;
        let parts = wishes.into_iter().map(|wish| wish.part(base)).collect();
        let mut groups = Vec::new();
        get_sheets(parts, address, None, 0, &mut groups);
        let is_old = !text[..text.floor_char_boundary(1000)]
            .to_ascii_lowercase()
            .contains("<!doctype html");
        if is_old {
            let sheet = Arc::new(Sheet::read(QUIRKS, None));
            document.own.push(browser(sheet));
        }
        let has_style = |id: Id| {
            let element = document.tree.element(id);
            element.is_some_and(|element| element.has("style") || element.has("bgcolor"))
        };
        let is_bare = groups.iter().all(Vec::is_empty) && !document.tree.inside(TOP).any(has_style);
        // Pages with scripts can still get their styles later.
        if is_bare && document.tree.find("script").is_none() {
            document.make_bare();
        }
        for ((node, key), sources) in keys.into_iter().zip(groups) {
            document.styled.insert(node, Styled { key, sources });
        }
        document.sort_sheets();
        document
    }

    /// A page with nothing on it.
    pub fn empty() -> Self {
        let address = Address {
            is_secure: false,
            host: "unknown".to_string(),
            port: 80,
            path: "/".to_string(),
            part: String::new(),
        };
        Self::with(Tree::default(), Vec::new(), &address)
    }

    /// Makes a page out of text without any tags.
    pub fn plain(text: &str, address: &Address) -> Self {
        let text = text.replace('&', "&amp;").replace('<', "&lt;");
        let mut document = Self::read(
            &alloc::format!("<pre style=\"white-space: pre-wrap\">\n{text}</pre>"),
            address,
        );
        document.make_bare();
        document
    }

    /// Makes a page that only has a picture on it.
    pub fn picture(address: &Address) -> Self {
        let mut document = Self::read("<img style=\"display: block; margin: auto\">", address);
        if let Some(image) = document.tree.find("img") {
            let address = address.to_string();
            document.images.insert(image, address.into());
        }
        document.make_bare();
        document
    }

    /// Makes a page that only plays something.
    pub fn sound(address: &Address) -> Self {
        let place = "display: block; margin: 40vh auto 0; width: min(520px, 90%); height: 48px";
        let text = alloc::format!("<audio controls autoplay style=\"{place}\">");
        let mut document = Self::read(&text, address);
        if let Some(sound) = document.tree.find("audio") {
            let name = document.tree.name("src");
            let address = address.to_string();
            document.tree.set(sound, name, Some(&address));
        }
        document.make_bare();
        document.look_again();
        document.title = super::names::choose("", &address.path, "audio/mpeg");
        document
    }

    /// Makes a page that only shows a film.
    pub fn film(address: &Address) -> Self {
        let text = "<body style=\"margin: 0; background: #000; display: flex; height: 100vh; \
                    align-items: center; justify-content: center\">\
                    <video controls autoplay style=\"width: 100%; height: 100vh\">";
        let mut document = Self::read(text, address);
        if let Some(film) = document.tree.find("video") {
            let name = document.tree.name("src");
            document.tree.set(film, name, Some(&address.to_string()));
        }
        document.look_again();
        document.title = super::names::choose("", &address.path, "video/mp4");
        document
    }

    fn make_bare(&mut self) {
        self.own.push(browser(Arc::new(Sheet::read(BARE, None))));
    }

    fn read(text: &str, address: &Address) -> Self {
        let parse::Parsed { tree, owners } = parse::read(text);
        let mut document = Self::with(tree, owners, address);
        document.look_again();
        document
    }

    fn with(tree: Tree, owners: Vec<(Id, Id)>, address: &Address) -> Self {
        Self {
            seen: tree.version,
            tree,
            title: String::new(),
            address: address.clone(),
            base: address.clone(),
            own: Vec::from([browser(Arc::new(Sheet::read(DEFAULT, None)))]),
            scopes: BTreeMap::new(),
            styled: BTreeMap::new(),
            changed: BTreeMap::new(),
            adopted: BTreeMap::new(),
            known: BTreeMap::new(),
            forms: Vec::new(),
            fields: Vec::new(),
            places: BTreeMap::new(),
            owners,
            images: BTreeMap::new(),
        }
    }

    /// Finds out everything about the page that is in its tree.
    fn look_again(&mut self) {
        let (tree, address) = (&self.tree, &self.address);
        let base = tree.find("base");
        let base = base.and_then(|base| address.join(tree.element(base)?.get("href")?));
        self.base = base.unwrap_or_else(|| address.clone());
        let is_title =
            |&id: &Id| tree.is(id, "title") && !tree.around(id).any(|id| tree.is(id, "svg"));
        let title = tree.inside(TOP).find(is_title);
        self.title = title.map_or(String::new(), |id| tree.text(id));
        (self.forms, self.fields) = form::collect(tree, &self.owners, &self.base);
        let fields = self.fields.iter().enumerate();
        self.places = fields.map(|(place, field)| (field.node, place)).collect();
        self.images = images(tree, &self.base);
        self.seen = tree.version;
    }

    /// The page has another address now, but it is still the same one.
    pub fn move_to(&mut self, address: &Address) {
        self.address = address.clone();
        self.look_again();
    }

    /// Follows the changes in the tree. Returns whether there are other styles now, and
    /// starts to load what is not here.
    pub fn refresh(&mut self, threads: &mut Vec<SheetThread>) -> bool {
        if self.tree.version == self.seen {
            return false;
        }
        self.look_again();
        let mut is_changed = false;
        let wishes = self.style_wishes();
        let nodes: Vec<Id> = wishes.iter().map(|wish| wish.node).collect();
        for wish in wishes {
            let (node, key) = (wish.node, wish.key);
            if self.styled.get(&node).is_some_and(|known| known.key == key) {
                continue;
            }
            is_changed = true;
            let sources = match wish.what {
                What::Text(text, media) => {
                    let known = self.known.get(&key).cloned();
                    let sheet = known.unwrap_or_else(|| {
                        let mut sheet = Sheet::read(&text, Some(&self.base));
                        if let Some(media) = &media {
                            sheet.only_for(media);
                        }
                        Arc::new(sheet)
                    });
                    self.known.insert(key, sheet.clone());
                    let has_more = !sheet.imports.is_empty();
                    if has_more {
                        let (base, media) = (self.base.clone(), media.clone());
                        let part = move || Part::Here(Sheet::read(&text, Some(&base)), media);
                        load_sheets(node, key, part, self.address.clone(), threads);
                    }
                    Vec::from([page(sheet)])
                }
                What::Address(wanted) => {
                    let page = self.address.clone();
                    load_sheets(node, key, move || Part::There(wanted), page, threads);
                    // The old one stays until the new one is here.
                    let old = self.styled.remove(&node);
                    old.map_or(Vec::new(), |old| old.sources)
                }
            };
            self.styled.insert(node, Styled { key, sources });
        }
        let count = self.styled.len();
        self.styled.retain(|node, _| nodes.contains(node));
        is_changed |= self.styled.len() != count;
        // Their order could be another one, too.
        self.sort_sheets() || is_changed
    }

    /// Takes the sheets that a thread has got. Returns whether something wants them.
    pub fn take_sheets(&mut self, done: SheetThread) -> bool {
        let sources = done.thread.wait().0;
        let styled = self.styled.get_mut(&done.node);
        let Some(styled) = styled.filter(|styled| styled.key == done.key) else {
            return false;
        };
        styled.sources = sources;
        self.sort_sheets();
        true
    }

    /// Puts all sheets into the order of the page. Returns whether that is new.
    fn sort_sheets(&mut self) -> bool {
        let mut scopes: BTreeMap<Id, Vec<Source>> = BTreeMap::new();
        for id in self.style_nodes() {
            if let Some(styled) = self.styled.get(&id) {
                let top = self.tree.top_of(id);
                scopes
                    .entry(top)
                    .or_default()
                    .extend(styled.sources.iter().cloned());
            }
        }
        for (&top, texts) in &self.adopted {
            for text in texts {
                let key = number_of(&[text]);
                let sheet = self
                    .known
                    .entry(key)
                    .or_insert_with(|| Arc::new(Sheet::read(text, Some(&self.base))));
                scopes.entry(top).or_default().push(page(sheet.clone()));
            }
        }
        let is_same = scopes.len() == self.scopes.len()
            && scopes
                .iter()
                .zip(&self.scopes)
                .all(|((one, new), (two, old))| {
                    let mut pairs = new.iter().zip(old);
                    one == two
                        && new.len() == old.len()
                        && pairs.all(|(new, old)| Arc::ptr_eq(&new.sheet, &old.sheet))
                });
        self.scopes = scopes;
        !is_same
    }

    pub fn rules(&self, window: &Window) -> Scopes {
        let scopes = self.scopes.iter().map(|(&top, sources)| (top, sources));
        Scopes::new(&self.own, scopes, window)
    }

    pub fn field(&self, node: Id) -> Option<&Field> {
        self.places.get(&node).map(|&place| &self.fields[place])
    }

    /// The elements that could have styles, in the order of the page.
    fn style_nodes(&self) -> Vec<Id> {
        let mut nodes = Vec::new();
        let mut tops = Vec::from([TOP]);
        while let Some(top) = tops.pop() {
            for id in self.tree.inside(top) {
                let own = self.tree.nodes[id].own;
                tops.extend(own.filter(|&own| self.tree.nodes[own].host.is_some()));
                if self.tree.is(id, "style") || self.tree.is(id, "link") {
                    nodes.push(id);
                }
            }
        }
        nodes
    }

    /// The styles in the page, and those that it wants from elsewhere.
    fn style_wishes(&self) -> Vec<Wish> {
        let mut wishes = Vec::new();
        for id in self.style_nodes() {
            let Some(element) = self.tree.element(id) else {
                continue;
            };
            let media = element.get("media").map(String::from);
            let is_off = element.has("disabled");
            if element.is("style") && !element.is_drawing && !is_off {
                let text = match self.changed.get(&id) {
                    Some(rules) => rules.join("\n"),
                    None => self.tree.raw_text(id),
                };
                let key = number_of(&[&text, media.as_deref().unwrap_or("")]);
                let what = What::Text(text, media);
                wishes.push(Wish {
                    node: id,
                    key,
                    what,
                });
            } else if element.is("link") && !is_off {
                let kinds = element.get("rel").unwrap_or("").to_ascii_lowercase();
                let mut kinds = kinds.split_ascii_whitespace();
                let is_sheet = kinds.clone().any(|kind| kind == "stylesheet");
                if is_sheet
                    && !kinds.any(|kind| kind == "alternate")
                    && let Some(address) = self.base.join(element.get("href").unwrap_or(""))
                    // Nobody on the way may change how a secure page looks.
                    && (address.is_secure || !self.base.is_secure)
                {
                    let media_text = media.as_deref().unwrap_or("");
                    let key = number_of(&[&address.to_string(), media_text]);
                    let what = What::Address(Wanted { address, media });
                    wishes.push(Wish {
                        node: id,
                        key,
                        what,
                    });
                }
            }
        }
        wishes
    }

    /// The address of the picture that an element shows, or would show.
    pub fn image_of(&self, id: Id) -> Option<Arc<str>> {
        match self.images.get(&id) {
            Some(address) if self.tree.version == self.seen => Some(address.clone()),
            _ => image(&self.tree, id, &self.base),
        }
    }

    /// The whole address of a picture in a style of the page.
    pub fn whole(&self, address: &Arc<str>) -> Arc<str> {
        if address.starts_with("data:") || address.contains("://") {
            return address.clone();
        }
        let whole = self.base.join(address);
        whole.map_or_else(|| address.clone(), |whole| whole.to_string().into())
    }

    /// Where a link goes.
    pub fn link(&self, id: Id) -> Option<Address> {
        let element = self.tree.element(id)?;
        let is_link = element.is("a") || element.is("area");
        let address = element.get("href").filter(|_| is_link)?;
        self.base.join(address.trim())
    }
}

fn browser(sheet: Arc<Sheet>) -> Source {
    Source {
        sheet,
        origin: Origin::Browser,
        layer: None,
    }
}

fn page(sheet: Arc<Sheet>) -> Source {
    Source {
        sheet,
        origin: Origin::Page,
        layer: None,
    }
}

/// One number for several texts.
fn number_of(texts: &[&str]) -> u64 {
    let numbers = texts.iter().map(|text| atom(text));
    numbers.fold(0, |all, one| all.rotate_left(7) ^ one)
}

/// Gets the sheets of an element while the page is already open.
fn load_sheets(
    node: Id,
    key: u64,
    part: impl FnOnce() -> Part + Send + 'static,
    page: Address,
    threads: &mut Vec<SheetThread>,
) {
    let thread = threads::start_with_stack(STACK, move || {
        let mut groups = Vec::new();
        get_sheets(Vec::from([part()]), &page, None, 0, &mut groups);
        Moved(groups.into_iter().flatten().collect())
    });
    if let Ok(thread) = thread {
        threads.push(SheetThread { node, key, thread });
    }
}

impl SheetThread {
    pub fn is_done(&self) -> bool {
        self.thread.is_done()
    }
}

fn load(address: &Address, page: Address) -> Option<Sheet> {
    let answer = fetch::get(address, None, "text/css,*/*;q=0.1", Purpose::Part(page)).ok()?;
    if answer.problem.is_some() || answer.kind().contains("html") {
        return None;
    }
    let (address, kind) = (answer.address.clone(), answer.kind());
    let text = super::html::to_text(&answer.body.read_all().ok()?, &kind);
    Some(Sheet::read(&text, Some(&address)))
}

/// Gets all sheets, and keeps their order. There is a group for every part, where those
/// that one asks for come before it.
fn get_sheets(
    parts: Vec<Part>,
    page: &Address,
    layer: Option<&str>,
    depth: usize,
    to: &mut Vec<Vec<Source>>,
) {
    struct Moved(Option<Sheet>);
    // SAFETY: As above, the thread that has read the sheet keeps nothing of it.
    unsafe impl Send for Moved {}

    let mut sheets: Vec<(Option<Sheet>, Option<String>)> = Vec::new();
    let mut threads: Vec<(usize, Thread<Moved>)> = Vec::new();
    for part in parts {
        match part {
            Part::Here(sheet, media) => sheets.push((Some(sheet), media)),
            Part::There(Wanted { media, .. }) if sheets.len() >= MOST_SHEETS => {
                sheets.push((None, media));
            }
            Part::There(Wanted { address, media }) => {
                if threads.len() >= MOST_AT_ONCE {
                    let (place, thread) = threads.remove(0);
                    sheets[place].0 = thread.wait().0;
                }
                let place = sheets.len();
                sheets.push((None, media));
                let own = (address.clone(), page.clone());
                match threads::start_with_stack(STACK, move || Moved(load(&own.0, own.1))) {
                    Ok(thread) => threads.push((place, thread)),
                    Err(_) => sheets[place].0 = load(&address, page.clone()),
                }
            }
        }
    }
    for (place, thread) in threads {
        sheets[place].0 = thread.wait().0;
    }
    for (sheet, media) in sheets {
        let mut group = Vec::new();
        if let Some(mut sheet) = sheet {
            if let Some(media) = media {
                sheet.only_for(&media);
            }
            let imports = core::mem::take(&mut sheet.imports);
            for import in imports.into_iter().filter(|_| depth < DEEPEST) {
                let address = match sheet.address() {
                    Some(base) => base.join(&import.address),
                    None => Address::parse(&import.address),
                };
                let Some(address) = address else { continue };
                let wanted = Part::There(Wanted {
                    address,
                    media: None,
                });
                let layer = import.layer.as_deref().or(layer);
                let mut inner = Vec::new();
                get_sheets(Vec::from([wanted]), page, layer, depth + 1, &mut inner);
                for mut source in inner.into_iter().flatten() {
                    if let Some(sheet) = Arc::get_mut(&mut source.sheet) {
                        sheet.only_if(&import.condition);
                    }
                    group.push(source);
                }
            }
            group.push(Source {
                sheet: Arc::new(sheet),
                origin: Origin::Page,
                layer: layer.map(Into::into),
            });
        }
        to.push(group);
    }
}

/// Finds the best address in a list like "small.jpg 400w, large.jpg 800w".
fn from_list(list: &str) -> Option<&str> {
    let mut best: Option<(f32, &str)> = None;
    // A comma can also be in an address, but then nothing but a space ends it.
    for part in list.split(", ").flat_map(|part| part.split(",\n")) {
        let mut words = part.trim().split_ascii_whitespace();
        let Some(address) = words.next() else {
            continue;
        };
        let size = words.next().unwrap_or("1x");
        let number = size[..size.len() - 1].parse::<f32>().unwrap_or(1.0);
        // As if one pixel of a picture was one of the page.
        let distance = if size.ends_with('w') {
            let missing = 800.0 - number;
            if missing > 0.0 {
                missing * 3.0
            } else {
                -missing
            }
        } else {
            (number - 1.0).abs() * 1000.0
        };
        if best.is_none_or(|(known, _)| distance < known) {
            best = Some((distance, address.trim_end_matches(',')));
        }
    }
    best.map(|(_, address)| address)
}

/// Finds out which pictures a page shows.
fn images(tree: &Tree, base: &Address) -> BTreeMap<Id, Arc<str>> {
    let mut images = BTreeMap::new();
    let mut tops = Vec::from([TOP]);
    while let Some(top) = tops.pop() {
        for id in tree.inside(top) {
            let own = tree.nodes[id].own;
            tops.extend(own.filter(|&own| tree.nodes[own].host.is_some()));
            if let Some(address) = image(tree, id, base) {
                images.insert(id, address);
            }
        }
    }
    images
}

/// The whole address of the picture of an element.
fn image(tree: &Tree, id: Id, base: &Address) -> Option<Arc<str>> {
    let element = tree.element(id)?;
    let is_image = element.is("img") || element.is("input") && element.has("src");
    let address = if is_image {
        // Many pages only put the real address there with a program.
        let own = |name: &str| element.get(name).filter(|value| !value.is_empty());
        let real = own("src").filter(|address| !address.starts_with("data:"));
        let list = || own("srcset").and_then(from_list);
        let later = || own("data-src").or_else(|| own("data-lazy-src"));
        let later_list = || own("data-srcset").and_then(from_list);
        let around = || {
            let around = tree.nodes[id].parent.filter(|&id| tree.is(id, "picture"))?;
            let mut sources = tree.children(around).filter(|&id| tree.is(id, "source"));
            sources.find_map(|id| {
                let source = tree.element(id)?;
                let kind = source.get("type").unwrap_or("");
                let is_known = kind.is_empty()
                    || super::super::pictures::KINDS
                        .iter()
                        .any(|known| kind.starts_with(known));
                let list = source.get("srcset").or_else(|| source.get("data-srcset"));
                from_list(list.filter(|_| is_known)?)
            })
        };
        real.or_else(later)
            .or_else(list)
            .or_else(later_list)
            .or_else(around)
            .or_else(|| own("src"))
    } else if element.is("video") {
        element.get("poster")
    } else {
        None
    }?;
    if address.starts_with("data:") {
        return Some(address.into());
    }
    Some(base.join(address)?.to_string().into())
}
