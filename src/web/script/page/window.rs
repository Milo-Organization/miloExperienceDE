//! What scripts want from the window: timers, answers from servers, other pages and a
//! place to keep things.

use super::Tool;
use crate::pages::address::Address;
use crate::pages::fetch::{Gives, NAME, Purpose, Question};
use crate::pages::tree::{Id, atom};
use crate::script::run::Engine;
use crate::script::run::objects::Call;
use crate::script::run::promises::Job;
use crate::script::run::values::{Fallible, Id as Thing, Value};
use crate::script::runner::Run;
use crate::window::view::Place;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub(super) const TOOLS: &[Tool] = &[
    ("setTimer", 3, set_timer),
    ("clearTimer", 1, clear_timer),
    ("nextFrame", 1, next_frame),
    ("clearFrame", 1, clear_frame),
    ("later", 1, later),
    ("keepScript", 2, keep_script),
    ("hear", 1, hear),
    ("hearLayout", 1, hear_layout),
    ("go", 2, go),
    ("open", 1, open),
    ("reload", 0, reload),
    ("move", 1, go_along),
    ("submit", 2, submit),
    ("usual", 2, usual),
    ("stay", 0, stay),
    ("ask", 2, ask),
    ("address", 0, address),
    ("base", 0, base),
    ("moveTo", 3, move_to),
    ("places", 0, places),
    ("send", 6, send),
    ("stop", 1, stop),
    ("import", 2, import),
    ("run", 0, run),
    ("inOrder", 0, in_order),
    ("state", 0, state),
    ("acted", 0, acted),
    ("name", 0, name),
    ("isSeen", 0, is_seen),
    ("currentScript", 0, current_script),
    ("copy", 1, copy),
    ("answered", 0, answered),
    ("pause", 1, pause),
    ("random", 1, random),
];

pub struct Timer {
    id: i32,
    /// When it is time, and how long until the time after that.
    pub at: u64,
    pub every: Option<u64>,
    pub function: Value,
}

impl Timer {
    pub fn roots(&self, add: &mut dyn FnMut(Value)) {
        add(self.function);
    }
}

/// Something that only the browser around the page can do.
pub enum Wish {
    /// Opens another page. It can take the place of this one in the history.
    Go {
        address: Address,
        replaces: bool,
    },
    Open(Address),
    Reload,
    /// So many pages back or forward.
    Move(i32),
    /// Sends a form, with the button that was clicked.
    Send(Id, Option<Id>),
    /// What a key or a click usually does. The number says which one it was.
    Key(u32),
    Click(Id),
    /// Puts the cursor into a text field, where the mouse is.
    Press(Id),
    /// Leaves the marks as they were before the mouse went down.
    Stay,
    Copy(String),
    /// Shows a text and waits. Says whether there are two answers.
    Ask(String, bool),
}

/// A question for a server.
pub struct Request {
    pub id: i32,
    pub question: Question,
}

/// A script wants a module: its name, and the address of the script.
pub struct Import {
    pub name: String,
    pub from: String,
    pub promise: Thing,
    /// The module on its way, or why there is none.
    pub run: Option<Run>,
    pub problem: Option<String>,
}

impl Import {
    pub fn roots(&self, add: &mut dyn FnMut(Value)) {
        add(Value::Object(self.promise));
    }
}

fn set_timer(engine: &mut Engine, call: Call) -> Fallible {
    let function = call.get(engine, 0);
    let delay = engine.to_number(call.get(engine, 1))?;
    // Everything that makes no sense is no time at all.
    let delay = delay.clamp(0.0, 2_147_483_647.0) as u64;
    let repeats = engine.is_true(call.get(engine, 2));
    let page = &mut engine.page;
    let id = page.next_timer;
    page.next_timer += 1;
    page.timers.push(Timer {
        id,
        at: uno::uptime() + delay,
        every: repeats.then_some(delay.max(4)),
        function,
    });
    Ok(Value::Int(id))
}

fn clear_timer(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_number(call.get(engine, 0))? as i32;
    engine.page.timers.retain(|timer| timer.id != id);
    Ok(Value::Undefined)
}

fn next_frame(engine: &mut Engine, call: Call) -> Fallible {
    let function = call.get(engine, 0);
    let page = &mut engine.page;
    let id = page.next_timer;
    page.next_timer += 1;
    page.frames.push((id, function));
    Ok(Value::Int(id))
}

fn clear_frame(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_number(call.get(engine, 0))? as i32;
    engine.page.frames.retain(|(frame, _)| *frame != id);
    Ok(Value::Undefined)
}

/// keepScript(address, bytes): a script that a page made itself. Without bytes, nobody
/// needs it any more.
fn keep_script(engine: &mut Engine, call: Call) -> Fallible {
    let address = engine.to_string(call.get(engine, 0))?;
    let bytes = engine.bytes_of(call.get(engine, 1));
    match bytes.map(|bytes| String::from_utf8_lossy(bytes).into_owned()) {
        Some(text) => engine.page.made.insert(address, text),
        None => engine.page.made.remove(&address),
    };
    Ok(Value::Undefined)
}

/// Calls a function as soon as nothing else runs.
fn later(engine: &mut Engine, call: Call) -> Fallible {
    let function = call.get(engine, 0);
    engine.jobs.push_back(Job::Call(function));
    Ok(Value::Undefined)
}

/// Something listens to events of this kind from now on.
fn hear(engine: &mut Engine, call: Call) -> Fallible {
    let kind = engine.to_string(call.get(engine, 0))?;
    engine.page.heard.insert(atom(&kind));
    Ok(Value::Undefined)
}

/// Something wants to know when things get other places.
fn hear_layout(engine: &mut Engine, call: Call) -> Fallible {
    engine.page.hears_layout = engine.is_true(call.get(engine, 0));
    Ok(Value::Undefined)
}

impl Engine {
    fn whole_address(&mut self, value: Value) -> Fallible<Address> {
        let text = self.to_string(value)?;
        match self.page.document().base.join(&text) {
            Some(address) => Ok(address),
            None => {
                let text = alloc::format!("'{text}' is not an address that this can open.");
                self.page_error("SyntaxError", &text)
            }
        }
    }

    fn wish(&mut self, wish: Wish) -> Fallible {
        // A page that wants something all the time does not get everything.
        if self.page.wishes.len() < 100 {
            self.page.wishes.push(wish);
        }
        Ok(Value::Undefined)
    }
}

/// go(address, replaces)
fn go(engine: &mut Engine, call: Call) -> Fallible {
    let address = engine.whole_address(call.get(engine, 0))?;
    let replaces = engine.is_true(call.get(engine, 1));
    engine.wish(Wish::Go { address, replaces })
}

fn open(engine: &mut Engine, call: Call) -> Fallible {
    let address = engine.whole_address(call.get(engine, 0))?;
    engine.wish(Wish::Open(address))
}

fn reload(engine: &mut Engine, _: Call) -> Fallible {
    engine.wish(Wish::Reload)
}

fn go_along(engine: &mut Engine, call: Call) -> Fallible {
    let steps = engine.to_number(call.get(engine, 0))?;
    engine.wish(Wish::Move(steps as i32))
}

fn submit(engine: &mut Engine, call: Call) -> Fallible {
    let form = engine.node_of(call.get(engine, 0))?;
    let button = engine.node_in(call.get(engine, 1));
    engine.wish(Wish::Send(form, button))
}

/// usual(kind, what): lets the browser do what a key or a click is for.
fn usual(engine: &mut Engine, call: Call) -> Fallible {
    let what = call.get(engine, 1);
    let kind = engine.to_string(call.get(engine, 0))?;
    match engine.node_in(what) {
        Some(node) if kind == "press" => engine.wish(Wish::Press(node)),
        Some(node) => engine.wish(Wish::Click(node)),
        None => {
            let number = engine.to_number(what)?;
            engine.wish(Wish::Key(number as u32))
        }
    }
}

/// The press of the mouse should not mark anything.
fn stay(engine: &mut Engine, _: Call) -> Fallible {
    engine.wish(Wish::Stay)
}

fn ask(engine: &mut Engine, call: Call) -> Fallible {
    let text = engine.to_string(call.get(engine, 0))?;
    let has_choice = engine.is_true(call.get(engine, 1));
    engine.page.answer = None;
    engine.wish(Wish::Ask(text, has_choice))
}

fn address(engine: &mut Engine, _: Call) -> Fallible {
    let address = engine.page.view.address.to_string();
    Ok(engine.text(&address))
}

fn base(engine: &mut Engine, _: Call) -> Fallible {
    let address = engine.page.document().base.to_string();
    Ok(engine.text(&address))
}

/// moveTo(address, state, replaces): the page has another address without loading
/// again. The state is a number that comes back when someone goes there.
fn move_to(engine: &mut Engine, call: Call) -> Fallible {
    let address = engine.whole_address(call.get(engine, 0))?;
    let state = engine.to_number(call.get(engine, 1))? as u32;
    let replaces = engine.is_true(call.get(engine, 2));
    let view = &mut engine.page.view;
    let old = &view.address;
    let is_same =
        (old.is_secure, &old.host, old.port) == (address.is_secure, &address.host, address.port);
    if !is_same {
        let text =
            "A history state object with this address cannot be made in a page from elsewhere.";
        return engine.page_error("SecurityError", text);
    }
    if !replaces {
        let place = view.place();
        view.before.push(place);
        view.after.clear();
    }
    view.state = state;
    view.address = address.clone();
    engine.page.document_mut().move_to(&address);
    Ok(Value::Undefined)
}

/// How many places the history has.
fn places(engine: &mut Engine, _: Call) -> Fallible {
    let view = &engine.page.view;
    let count = |places: &Vec<Place>| places.len();
    Ok(Value::count(
        1 + view.outside + count(&view.before) + count(&view.after),
    ))
}

/// send(method, address, headers, body, how, gives): asks a server. The headers are a
/// list of names and values, one after the other. "gives" says who gets cookies. Returns
/// the number of the request.
fn send(engine: &mut Engine, call: Call) -> Fallible {
    let method = engine.to_string(call.get(engine, 0))?;
    let address = engine.whole_address(call.get(engine, 1))?;
    let mut headers = Vec::new();
    let list = engine.list_of(call.get(engine, 2))?;
    for pair in list.chunks(2) {
        if let &[name, value] = pair {
            headers.push((engine.to_string(name)?, engine.to_string(value)?));
        }
    }
    let body = call.get(engine, 3);
    let body = engine.bytes_of(body).map(Vec::from);
    let how = engine.to_string(call.get(engine, 4))?;
    let gives = engine.to_string(call.get(engine, 5))?;
    let page = &mut engine.page;
    let id = page.next_timer;
    page.next_timer += 1;
    let from = page.view.address.clone();
    let mut question = Question::new(address, "*/*", Purpose::Part(from.clone()));
    question.method = method;
    question.headers = headers;
    question.body = body;
    question.page = Some(from);
    question.is_open = how == "no-cors";
    question.stays = how == "same-origin";
    question.gives = match gives.as_str() {
        "omit" => Gives::Nothing,
        "include" => Gives::Site,
        _ => Gives::OwnServer,
    };
    page.requests.push(Request { id, question });
    Ok(Value::Int(id))
}

/// Forgets a request. An answer that still comes goes nowhere.
fn stop(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.to_number(call.get(engine, 0))? as i32;
    engine.page.requests.retain(|request| request.id != id);
    engine.page.stopped.push(id);
    Ok(Value::Undefined)
}

/// import(name, from): a promise for a module.
fn import(engine: &mut Engine, call: Call) -> Fallible {
    let name = engine.to_string(call.get(engine, 0))?;
    let from = engine.to_string(call.get(engine, 1))?;
    let promise = engine.new_promise();
    let import = Import {
        name,
        from,
        promise,
        run: None,
        problem: None,
    };
    engine.page.imports.push(import);
    Ok(Value::Object(promise))
}

/// Runs a script that is in the page, if it did not run yet.
fn run(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    if !engine.page.started.insert(id) || !engine.page.is_script(id) {
        return Ok(Value::Undefined);
    }
    let text = engine.page.tree().raw_text(id);
    let address = engine.page.view.address.to_string();
    let before = engine.page.current.replace(id);
    let script = engine.page.script.replace(id);
    let result = engine.build_now(text, &address);
    let result = result.and_then(|first| {
        let main = engine.closure(first, None, None);
        engine.call(main, Value::Undefined, &[])
    });
    engine.page.current = before;
    engine.page.script = script;
    if let Err(error) = result {
        // What put it there goes on.
        engine.report(error);
    }
    Ok(Value::Undefined)
}

/// This script has to wait for the ones before it.
fn in_order(engine: &mut Engine, call: Call) -> Fallible {
    let id = engine.node_of(call.this)?;
    engine.page.ordered.insert(id);
    Ok(Value::Undefined)
}

/// "loading", "interactive" or "complete".
fn state(engine: &mut Engine, _: Call) -> Fallible {
    let state = engine.page.state;
    Ok(engine.text(state))
}

/// Did someone just click or press something? Only then new tabs may open.
fn acted(engine: &mut Engine, _: Call) -> Fallible {
    Ok(engine.page.was_used().into())
}

/// What this browser calls itself.
fn name(engine: &mut Engine, _: Call) -> Fallible {
    Ok(engine.text(NAME))
}

fn is_seen(engine: &mut Engine, _: Call) -> Fallible {
    Ok(engine.page.is_seen.into())
}

fn current_script(engine: &mut Engine, _: Call) -> Fallible {
    Ok(engine.node(engine.page.script))
}

/// Only pages that someone just clicked may change what "paste" gives.
fn copy(engine: &mut Engine, call: Call) -> Fallible {
    if !engine.page.was_used() {
        return engine.page_error("NotAllowedError", "Write permission denied.");
    }
    let text = engine.to_string(call.get(engine, 0))?;
    engine.wish(Wish::Copy(text))
}

/// The answer to `ask`, or undefined as long as there is none.
fn answered(engine: &mut Engine, _: Call) -> Fallible {
    let answer = engine.page.answer.take();
    Ok(answer.map_or(Value::Undefined, Value::Bool))
}

/// pause(isWaiting): lets everything else go on for a moment, or a server answer.
/// Returns false if that is not possible here.
fn pause(engine: &mut Engine, call: Call) -> Fallible {
    if engine.depth > 0 {
        return Ok(Value::Bool(false));
    }
    engine.page.is_waiting = engine.is_true(call.get(engine, 0));
    engine.page.is_paused = true;
    engine.pause_at = 0;
    engine.patience = 1;
    Ok(Value::Bool(true))
}

fn random(engine: &mut Engine, call: Call) -> Fallible {
    let count = engine.to_number(call.get(engine, 0))?;
    if !(0.0..=65536.0).contains(&count) {
        return engine.page_error("QuotaExceededError", "This is too much at once.");
    }
    let mut bytes = alloc::vec![0; count as usize];
    uno::fill_with_random(&mut bytes);
    Ok(engine.new_byte_list(bytes))
}

impl super::Page {
    /// Did someone click or press something just now?
    pub fn was_used(&self) -> bool {
        self.acted != 0 && uno::uptime() - self.acted < 5000
    }

    /// Is it a script for this browser, and not data or a module?
    pub fn is_script(&self, id: Id) -> bool {
        let element = self.tree().element(id);
        element.is_some_and(|element| kind_of_script(element) == ScriptKind::Classic)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScriptKind {
    Classic,
    Module,
    /// Says where modules are.
    Map,
    /// Only data for other scripts.
    Other,
}

pub fn kind_of_script(element: &crate::pages::tree::Element) -> ScriptKind {
    let kind = element
        .get("type")
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let kind = kind.split(';').next().unwrap_or("");
    match kind {
        ""
        | "text/javascript"
        | "application/javascript"
        | "text/ecmascript"
        | "application/ecmascript"
        | "application/x-javascript"
        | "text/jscript"
        | "text/x-javascript" => {
            // For browsers that know no modules.
            if element.has("nomodule") {
                ScriptKind::Other
            } else {
                ScriptKind::Classic
            }
        }
        "module" => ScriptKind::Module,
        "importmap" => ScriptKind::Map,
        _ => ScriptKind::Other,
    }
}
