//! Gets scripts and answers from servers, and decides which script runs next.

use super::modules::{Modules, Run, Step};
use super::tasks::Task;
use super::{Phase, Running, Scripts, every};
use crate::pages::address::Address;
use crate::pages::fetch::{self, Gives, Purpose, Question};
use crate::pages::load::data_of;
use crate::pages::tree::{Element, Id, Tree};
use crate::script::build::build;
use crate::script::code::Built;
use crate::script::page::{Request, ScriptKind, kind_of_script};
use crate::script::read::parse;
use crate::script::run::Engine;
use crate::script::run::values::Value;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
use uno::threads::{self, Thread};

/// How many scripts load at the same time, and how many requests run.
pub const MOST_AT_ONCE: usize = 5;
const MOST_REQUESTS: usize = 6;
const STACK: usize = 1 << 20;
/// Every script gets another number. Small ones are for those of the engine.
static NUMBER: AtomicU32 = AtomicU32::new(1 << 24);

/// What came back from a server for a request of a script.
pub struct Reply {
    pub status: i32,
    pub says: String,
    pub address: String,
    pub headers: Vec<(String, String)>,
    pub bytes: Vec<u8>,
}

/// What a thread brings.
pub enum Arrived {
    Script(Result<Fetched, String>),
    Reply(Result<Reply, String>),
}
// SAFETY: The thread that makes it keeps nothing of it.
unsafe impl Send for Arrived {}

/// A script that got read, and where it was in the end.
pub struct Fetched {
    pub built: Built,
    pub address: String,
}

pub type ScriptThread = Thread<Arrived>;

/// Where the text of a script is.
#[derive(Clone)]
pub enum Source {
    Here(String, String),
    There(Address),
}

enum State {
    Waiting(Source),
    Loading(ScriptThread),
    Ready(Fetched),
    Failed(String),
    /// A module, which first needs all others that it uses.
    Module(Run),
}

struct Script {
    node: Id,
    is_from_address: bool,
    state: State,
}

#[derive(Default)]
pub struct Loader {
    /// Those that run in the order of the page, before it is ready.
    blocking: VecDeque<Script>,
    /// These run after them, again in order.
    deferred: VecDeque<Script>,
    /// Scripts that came later but keep their order.
    ordered: VecDeque<Script>,
    /// These run as soon as they are there.
    free: Vec<Script>,
    /// Scripts that just came into the page.
    late: Vec<(Id, ScriptKind)>,
    requests: VecDeque<Request>,
    asking: Vec<(i32, ScriptThread)>,
    /// Threads that nobody waits for.
    old: Vec<ScriptThread>,
}

/// Reads a script with as much stack as it can need.
fn read(text: String, is_module: bool) -> Result<Built, String> {
    let need = text
        .len()
        .saturating_mul(16 << 10)
        .saturating_add(256 << 10);
    let stack = need.min(parse::STACK);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let result = threads::start_with_stack(stack, move || Pair(build(text, is_module, number)));
    match result {
        Ok(thread) => {
            let built = thread.wait().0;
            built.map_err(|problem| format!("SyntaxError: {}", problem.text))
        }
        Err(error) => Err(error.to_string()),
    }
}

struct Pair(Result<Built, crate::script::read::tokens::Problem>);
// SAFETY: As above.
unsafe impl Send for Pair {}

/// Gets a script in a thread and reads it.
pub fn start(source: Source, page: Address, is_module: bool) -> Result<ScriptThread, String> {
    let work = move || {
        let (text, address) = match source {
            Source::Here(text, address) => (text, address),
            Source::There(address) => {
                let purpose = Purpose::Part(page.clone());
                let mut question = Question::new(address, "*/*", purpose);
                question.page = Some(page);
                question.is_open = !is_module;
                if is_module {
                    question.gives = Gives::OwnServer;
                }
                let answer = fetch::send(question)?;
                if let Some(problem) = answer.problem {
                    return Err(problem);
                }
                let kind = answer.kind();
                if kind.contains("html") {
                    return Err("this is a page and no script".to_string());
                }
                let address = answer.address.to_string();
                let bytes = answer.body.read_all()?;
                let mut text = String::from_utf8_lossy(&bytes).into_owned();
                if is_module && kind.contains("json") {
                    text.insert_str(0, "export default ");
                }
                (text, address)
            }
        };
        read(text, is_module).map(|built| Fetched { built, address })
    };
    let thread = threads::start_with_stack(STACK, move || Arrived::Script(work()));
    thread.map_err(|error| error.to_string())
}

fn ask(question: Question) -> Result<Reply, String> {
    let page = question.page.as_ref().map(|page| page.start().to_string());
    let answer = fetch::send(question)?;
    let is_foreign = page.is_none_or(|page| page != answer.address.start());
    let headers = answer.headers(is_foreign);
    let (status, says) = answer
        .status
        .split_once(' ')
        .unwrap_or((&answer.status, ""));
    Ok(Reply {
        status: status.parse().unwrap_or(0),
        says: says.to_string(),
        address: answer.address.to_string(),
        headers,
        bytes: answer.body.read_all()?,
    })
}

impl Script {
    fn new(tree: &Tree, id: Id, element: &Element, base: &Address, own: &Address) -> Self {
        let address = element.get("src").map(str::trim);
        let state = match address {
            Some(address) => {
                if let Some(data) = data_of(address) {
                    let text = String::from_utf8_lossy(&data).into_owned();
                    State::Waiting(Source::Here(text, "data:".into()))
                } else if let Some(address) = base.join(address).filter(|_| !address.is_empty()) {
                    State::Waiting(Source::There(address))
                } else {
                    State::Failed(format!("\"{address}\" is not an address"))
                }
            }
            None => State::Waiting(Source::Here(tree.raw_text(id), own.to_string())),
        };
        Self {
            node: id,
            is_from_address: address.is_some(),
            state,
        }
    }

    fn is_loading(&self) -> bool {
        matches!(self.state, State::Loading(_))
    }

    /// Starts to load it, or takes it if it is there. Modules look after themselves.
    fn go_on(&mut self, page: &Address, room: &mut usize) {
        match &self.state {
            State::Waiting(source) if *room > 0 => {
                *room -= 1;
                self.state = match start(source.clone(), page.clone(), false) {
                    Ok(thread) => State::Loading(thread),
                    Err(problem) => State::Failed(problem),
                };
            }
            State::Loading(thread) if thread.is_done() => {
                let State::Loading(thread) =
                    core::mem::replace(&mut self.state, State::Failed(String::new()))
                else {
                    return;
                };
                self.state = match thread.wait() {
                    Arrived::Script(Ok(fetched)) => State::Ready(fetched),
                    Arrived::Script(Err(problem)) => State::Failed(problem),
                    Arrived::Reply(_) => return,
                };
            }
            _ => {}
        }
    }
}

/// What a script in the queue does.
enum Next {
    Waits,
    Started,
    /// It is through, and the next one can come.
    Over,
}

impl Loader {
    /// Finds all scripts that are in the page from the start.
    pub fn find(&mut self, engine: &mut Engine, modules: &mut Modules) {
        let scripts: Vec<Id> = every(engine.page.tree(), "script").collect();
        for id in scripts {
            let kind = engine.page.tree().element(id).map(kind_of_script);
            match kind {
                Some(ScriptKind::Map) => {
                    let text = engine.page.tree().raw_text(id);
                    modules.read_map(engine, &text);
                }
                Some(kind @ (ScriptKind::Classic | ScriptKind::Module)) => {
                    self.add(engine, modules, id, kind, true);
                }
                _ => {}
            }
        }
    }

    fn add(
        &mut self,
        engine: &mut Engine,
        modules: &mut Modules,
        id: Id,
        kind: ScriptKind,
        is_early: bool,
    ) {
        if !engine.page.started.insert(id) {
            return;
        }
        let document = engine.page.document();
        let Some(element) = document.tree.element(id) else {
            return;
        };
        let own = &engine.page.view.address;
        let mut script = Script::new(&document.tree, id, element, &document.base, own);
        if let Some(address) = element.get("src")
            && let Some(text) = engine.page.made.get(address)
        {
            script.state = State::Waiting(Source::Here(text.clone(), address.into()));
        }
        let is_async = element.has("async");
        let is_deferred = element.has("defer") && script.is_from_address;
        let is_module = kind == ScriptKind::Module;
        if is_module && let State::Waiting(source) = script.state {
            script.state = State::Module(modules.start(source, id));
        }
        if !is_early {
            if engine.page.ordered.contains(&id) {
                self.ordered.push_back(script);
            } else {
                self.free.push(script);
            }
        } else if is_async && (is_module || script.is_from_address) {
            self.free.push(script);
        } else if is_module || is_deferred {
            self.deferred.push_back(script);
        } else {
            self.blocking.push_back(script);
        }
    }

    /// Takes scripts and sheets that scripts put into the page.
    pub fn take_new(&mut self, engine: &mut Engine, tasks: &mut VecDeque<Task>) {
        for id in core::mem::take(&mut engine.page.wanted) {
            let Some(element) = engine.page.tree().element(id) else {
                continue;
            };
            if element.is("link") {
                let kinds = element.get("rel").unwrap_or("").to_ascii_lowercase();
                // Sheets say so when they are there. The others only save time.
                if kinds.contains("preload") || kinds.contains("prefetch") {
                    tasks.push_back(Task::event("load", Some(id)));
                }
                continue;
            }
            let kind = kind_of_script(element);
            if matches!(kind, ScriptKind::Classic | ScriptKind::Module) {
                self.late.push((id, kind));
            }
        }
    }

    pub fn start_requests(&mut self, engine: &mut Engine) {
        let page = &mut engine.page;
        self.requests.extend(core::mem::take(&mut page.requests));
        for id in core::mem::take(&mut page.stopped) {
            self.requests.retain(|request| request.id != id);
            if let Some(place) = self.asking.iter().position(|(one, _)| *one == id) {
                self.old.push(self.asking.swap_remove(place).1);
            }
        }
        while self.asking.len() < MOST_REQUESTS
            && let Some(request) = self.requests.pop_front()
        {
            let question = request.question;
            let thread = threads::start_with_stack(STACK, move || Arrived::Reply(ask(question)));
            if let Ok(thread) = thread {
                self.asking.push((request.id, thread));
            }
        }
    }

    pub fn is_loading(&self) -> bool {
        !self.asking.is_empty()
            || !self.free.is_empty()
            || !self.ordered.is_empty()
            || !self.late.is_empty()
    }

    fn all(&mut self) -> impl Iterator<Item = &mut Script> {
        let first = self.blocking.iter_mut().chain(&mut self.deferred);
        first.chain(&mut self.ordered).chain(&mut self.free)
    }

    pub fn end(mut self) -> Vec<ScriptThread> {
        let mut threads = core::mem::take(&mut self.old);
        threads.extend(self.asking.drain(..).map(|(_, thread)| thread));
        let lists = self.blocking.into_iter().chain(self.deferred);
        for script in lists.chain(self.ordered).chain(self.free) {
            if let State::Loading(thread) = script.state {
                threads.push(thread);
            }
        }
        threads
    }
}

impl Scripts {
    /// Takes what threads brought, and starts more.
    pub(super) fn take_threads(&mut self) {
        for (id, kind) in core::mem::take(&mut self.loader.late) {
            self.loader
                .add(&mut self.engine, &mut self.modules, id, kind, false);
        }
        let mut place = 0;
        while place < self.loader.asking.len() {
            if !self.loader.asking[place].1.is_done() {
                place += 1;
                continue;
            }
            let (id, thread) = self.loader.asking.swap_remove(place);
            if let Arrived::Reply(reply) = thread.wait() {
                if self.engine.is_busy() && self.engine.page.is_waiting {
                    self.answer_now(id, reply);
                } else {
                    self.tasks.push_back(Task::Answer(id, reply));
                }
            }
        }
        let mut place = 0;
        while place < self.loader.old.len() {
            if self.loader.old[place].is_done() {
                self.loader.old.swap_remove(place).wait();
            } else {
                place += 1;
            }
        }
        let page = self.engine.page.view.address.clone();
        let running = self
            .loader
            .all()
            .filter(|script| script.is_loading())
            .count();
        let mut room = MOST_AT_ONCE.saturating_sub(running);
        self.loader
            .all()
            .for_each(|script| script.go_on(&page, &mut room));
        self.modules.go_on(&mut self.engine, &page, &mut room);
    }

    /// Runs the next script if there is one, and says when the page is ready.
    pub(super) fn load_next(&mut self) -> bool {
        // Those that are there may start more.
        self.take_threads();
        while let Some(mut script) = self.loader.blocking.pop_front() {
            match self.run_script(&mut script) {
                Next::Waits => {
                    self.loader.blocking.push_front(script);
                    return self.run_free();
                }
                Next::Started => return true,
                Next::Over => {}
            }
        }
        if self.phase == Phase::Reading {
            self.engine.page.state = "interactive";
            while let Some(mut script) = self.loader.deferred.pop_front() {
                let next = self.run_script(&mut script);
                if matches!(next, Next::Waits)
                    || is_module(&script) && matches!(next, Next::Started)
                {
                    self.loader.deferred.push_front(script);
                }
                match next {
                    Next::Waits => return self.run_free(),
                    Next::Started => return true,
                    Next::Over => {}
                }
            }
            self.phase = Phase::Ready;
            self.start_task(Task::event("ready", None));
            return true;
        }
        if self.run_free() {
            return true;
        }
        let is_done = self.loader.free.is_empty() && self.loader.ordered.is_empty();
        if self.phase == Phase::Ready && is_done && !self.engine.page.view.waits_for_sheets() {
            self.phase = Phase::Complete;
            self.engine.page.state = "complete";
            self.start_task(Task::event("loaded", None));
            return true;
        }
        false
    }

    /// Runs one of those that do not wait for the page.
    fn run_free(&mut self) -> bool {
        if let Some(mut script) = self.loader.ordered.pop_front() {
            let next = self.run_script(&mut script);
            if matches!(next, Next::Waits) || is_module(&script) && matches!(next, Next::Started) {
                self.loader.ordered.push_front(script);
            }
            if !matches!(next, Next::Waits) {
                return true;
            }
        }
        for place in 0..self.loader.free.len() {
            let mut script = self.loader.free.remove(place);
            let next = self.run_script(&mut script);
            if matches!(next, Next::Waits) || is_module(&script) && matches!(next, Next::Started) {
                self.loader.free.insert(place, script);
            }
            if !matches!(next, Next::Waits) {
                return true;
            }
        }
        false
    }

    fn run_script(&mut self, script: &mut Script) -> Next {
        match &mut script.state {
            State::Waiting(_) | State::Loading(_) => Next::Waits,
            State::Failed(problem) => {
                let problem = core::mem::take(problem);
                self.fail_script(script, &problem);
                Next::Over
            }
            State::Ready(_) => {
                let State::Ready(fetched) =
                    core::mem::replace(&mut script.state, State::Failed(String::new()))
                else {
                    return Next::Over;
                };
                let engine = &mut *self.engine;
                engine.page.script = Some(script.node);
                engine.page.current = Some(script.node);
                self.running = Some(Running {
                    node: Some(script.node),
                    is_from_address: script.is_from_address,
                });
                let first = engine.link(fetched.built, fetched.address, false);
                let main = engine.closure(first, None, None);
                let window = Value::Object(engine.global);
                engine.start_task(main, window, &[]);
                Next::Started
            }
            State::Module(run) => match self.modules.step(&mut self.engine, run) {
                Step::Waits => Next::Waits,
                Step::Started => Next::Started,
                Step::Done => {
                    if script.is_from_address {
                        self.tasks.push_back(Task::event("load", Some(script.node)));
                    }
                    Next::Over
                }
                Step::Threw(error) => {
                    self.engine.report(error);
                    Next::Over
                }
                Step::Failed(problem) => {
                    self.fail_script(script, &problem);
                    Next::Over
                }
            },
        }
    }

    fn fail_script(&mut self, script: &Script, problem: &str) {
        let tree = self.engine.page.tree();
        let address = tree
            .element(script.node)
            .and_then(|element| element.get("src"));
        let text = format!(
            "A script did not load: {problem} ({})",
            address.unwrap_or("here")
        );
        self.engine.messages.push(text);
        if script.is_from_address {
            self.tasks
                .push_back(Task::event("error", Some(script.node)));
        }
    }
}

fn is_module(script: &Script) -> bool {
    matches!(script.state, State::Module(_))
}
