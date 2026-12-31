//! The side of the window: it starts the process of the engine, gives it the orders,
//! and stops it when a conversion is no longer wanted.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use benzaiten::output;

use crate::protocol::{self, Event, Level, Message, Order, Report, Request, Step};
use crate::{engine, lock};

/// Time that a conversion has to end when another one is asked for. A quick one goes
/// on, and what the engine keeps in memory makes the next ones faster.
const GRACE: Duration = Duration::from_millis(400);

const STOPPED: &str = "the conversion was stopped before its end";
const DIED: &str = "the conversion stopped by accident: this document may need too much \
                    memory, or be too complex";

/// How to start the engine.
#[derive(Debug, Clone)]
pub struct Program {
    pub path: PathBuf,
    pub args: Vec<OsString>,
}

impl Program {
    /// This program again.
    pub fn this() -> io::Result<Self> {
        // Still there when an update has replaced the file.
        let link = PathBuf::from("/proc/self/exe");
        let path = if cfg!(target_os = "linux") && link.exists() {
            link
        } else {
            std::env::current_exe()?
        };
        Ok(Self::engine(path))
    }

    /// The application at this place.
    pub fn engine(path: PathBuf) -> Self {
        Self {
            path,
            args: vec![engine::ARGUMENT.into(), engine::VERSION.into()],
        }
    }

    fn start(&self) -> io::Result<Child> {
        let mut command = Command::new(&self.path);
        command
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        // The name in the list of the processes.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::arg0(&mut command, "benzaiten-app");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command.spawn()
    }
}

/// Way to give orders to the engine.
pub struct Worker {
    desk: Arc<Desk>,
}

struct Desk {
    program: Program,
    state: Mutex<State>,
}

struct State {
    tell: Box<dyn Fn(Event) + Send>,
    /// The open document.
    request: Option<Request>,
    /// Number of the last conversion asked for.
    id: u64,
    /// Last version told.
    version: u64,
    /// Number of the last engine started, and of the last call.
    engines: u64,
    calls: u64,
    /// Only started for a document. The orders to one that is replaced, and its
    /// reports, no longer count.
    engine: Option<Engine>,
}

/// Data, and the last version that the engine told before it.
type Answer = Result<(u64, Vec<u8>)>;

/// A process of the engine. It is stopped when this is dropped, and those that wait
/// for its answers are told so.
struct Engine {
    number: u64,
    process: Arc<Mutex<Child>>,
    orders: Sender<Order>,
    /// Last conversion that has started, and whether it goes on.
    started: u64,
    converting: bool,
    exports: HashMap<u64, Sender<Answer>>,
    pages: HashMap<u64, Sender<Answer>>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        // The thread that listens to it waits for its end.
        let _ = lock(&self.process).kill();
    }
}

impl Worker {
    /// `tell` is called at each step, always in order.
    pub fn new(program: Program, tell: impl Fn(Event) + Send + 'static) -> Self {
        let state = State {
            tell: Box::new(tell),
            request: None,
            id: 0,
            version: 0,
            engines: 0,
            calls: 0,
            engine: None,
        };
        Self {
            desk: Arc::new(Desk {
                program,
                state: Mutex::new(state),
            }),
        }
    }

    /// Asks for a conversion, which replaces the last one. Gives its number.
    pub fn preview(&self, request: Request) -> u64 {
        let mut state = lock(&self.desk.state);
        state.id += 1;
        state.request = Some(request);
        if let Some(engine) = &state.engine {
            let (desk, number, id) = (self.desk.clone(), engine.number, state.id);
            // Without this thread, the last conversion only goes to its end.
            let _ = std::thread::Builder::new()
                .name("grace".to_string())
                .spawn(move || desk.overtake(number, id));
        }
        self.desk.ask(&mut state);
        state.id
    }

    /// Stops the conversion under way. The document stays open.
    pub fn cancel(&self) {
        let mut state = lock(&self.desk.state);
        let id = state.id;
        let busy = |engine: &mut Engine| engine.converting || engine.started < id;
        if state.request.is_some() && state.engine.take_if(busy).is_some() {
            state.lost(Step::Cancelled);
        }
    }

    pub fn close(&self) {
        let mut state = lock(&self.desk.state);
        state.request = None;
        let id = state.id;
        // A PDF that is being made is still written.
        let busy = |engine: &mut Engine| {
            engine.converting || (engine.started < id && engine.exports.is_empty())
        };
        state.engine.take_if(busy);
        if let Some(engine) = &state.engine {
            engine.send(Order::Close);
        }
    }

    /// Writes the PDF of the last conversion asked for, once it is done. Gives its
    /// version.
    pub fn export(&self, path: &Path) -> Result<u64> {
        let answer = {
            let mut state = lock(&self.desk.state);
            let call = state.call();
            let missing = match state.request {
                Some(_) => STOPPED,
                None => "no document is open",
            };
            let engine = state.engine.as_mut().context(missing)?;
            let (sender, answer) = channel();
            engine.exports.insert(call, sender);
            engine.send(Order::Export {
                call,
                path: path.to_path_buf(),
            });
            answer
        };
        // Written here: the end of the engine does not leave half of a file.
        let (version, pdf) = wait(&answer)?;
        output::replace(path, &pdf).with_context(|| format!("cannot write {}", path.display()))?;
        Ok(version)
    }

    /// PNG image of a page, `None` if this version is no longer there.
    pub fn page(&self, version: u64, page: usize, width: u32) -> Option<Vec<u8>> {
        let answer = {
            let mut state = lock(&self.desk.state);
            let call = state.call();
            let engine = state.engine.as_mut()?;
            let (sender, answer) = channel();
            engine.pages.insert(call, sender);
            engine.send(Order::Page {
                call,
                version,
                page,
                width,
            });
            answer
        };
        wait(&answer).ok().map(|(_, image)| image)
    }

    /// Number that the system gives to the process of the engine, if there is one.
    pub fn process(&self) -> Option<u32> {
        let state = lock(&self.desk.state);
        let engine = state.engine.as_ref()?;
        let id = lock(&engine.process).id();
        Some(id)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        lock(&self.desk.state).engine = None;
    }
}

/// An engine that ends has no answer to give.
fn wait(answer: &Receiver<Answer>) -> Answer {
    answer.recv().unwrap_or_else(|_| Err(anyhow!(STOPPED)))
}

impl State {
    fn call(&mut self) -> u64 {
        self.calls += 1;
        self.calls
    }

    /// Tells a step that the engine cannot tell, since it is gone with its pages.
    fn lost(&mut self, step: Step) {
        self.version += 1;
        (self.tell)(Event {
            id: self.id,
            version: self.version,
            lost: true,
            step,
        });
    }

    fn lost_by(&mut self, error: &str) {
        self.lost(Step::Failed {
            messages: vec![Message {
                level: Level::Error,
                text: benzaiten::printable(error),
                fix: None,
            }],
        });
    }
}

impl Desk {
    /// Gives the last request to the engine, started if there is none.
    fn ask(self: &Arc<Self>, state: &mut State) {
        let Some(request) = state.request.clone() else {
            return;
        };
        if state.engine.is_none() {
            state.engines += 1;
            match self.start(state.engines) {
                Ok(engine) => state.engine = Some(engine),
                Err(err) => {
                    return state.lost_by(&format!("the conversion cannot start: {err}"));
                }
            }
        }
        if let Some(engine) = &state.engine {
            engine.send(Order::Preview {
                id: state.id,
                after: state.version,
                request,
            });
        }
    }

    /// Stops the engine if it is still at an older conversion than this one after a
    /// short time, and starts another.
    fn overtake(self: &Arc<Self>, number: u64, id: u64) {
        loop {
            std::thread::sleep(GRACE);
            let mut state = lock(&self.state);
            let Some(engine) = &state.engine else {
                return;
            };
            if engine.number != number || engine.started >= id || state.request.is_none() {
                return;
            }
            // Otherwise it makes a PDF, or it is about to start.
            if engine.converting {
                state.engine = None;
                state.lost(Step::Working);
                return self.ask(&mut state);
            }
        }
    }

    fn start(self: &Arc<Self>, number: u64) -> io::Result<Engine> {
        let mut process = self.program.start()?;
        let pipes = (process.stdin.take(), process.stdout.take());
        let process = Arc::new(Mutex::new(process));
        let (orders, receiver) = channel();
        let engine = Engine {
            number,
            process: process.clone(),
            orders,
            started: 0,
            converting: false,
            exports: HashMap::new(),
            pages: HashMap::new(),
        };
        if let (Some(input), Some(output)) = pipes {
            // A pipe can be full: nobody else waits for it.
            std::thread::Builder::new()
                .name("orders".to_string())
                .spawn(move || give(&receiver, input))?;
            let desk = self.clone();
            std::thread::Builder::new()
                .name("reports".to_string())
                .spawn(move || desk.listen(number, &process, output))?;
        }
        Ok(engine)
    }

    /// Follows an engine until its end.
    fn listen(&self, number: u64, process: &Mutex<Child>, output: ChildStdout) {
        let mut output = BufReader::new(output);
        while let Ok((report, data)) = protocol::read(&mut output) {
            let mut state = lock(&self.state);
            let State {
                engine: Some(engine),
                version,
                tell,
                ..
            } = &mut *state
            else {
                break;
            };
            if engine.number != number {
                break;
            }
            match report {
                Report::Step(event) => {
                    engine.started = event.id;
                    engine.converting = matches!(event.step, Step::Working);
                    *version = event.version;
                    tell(event);
                }
                Report::Answer { call, error } => {
                    let waiting = engine.exports.remove(&call);
                    if let Some(waiting) = waiting.or_else(|| engine.pages.remove(&call)) {
                        let answer =
                            error.map_or(Ok((*version, data)), |error| Err(anyhow!(error)));
                        let _ = waiting.send(answer);
                    }
                }
            }
        }
        {
            let mut process = lock(process);
            // Already ended, unless its reports make no sense.
            let _ = process.kill();
            let _ = process.wait();
        }
        let mut state = lock(&self.state);
        let this = |engine: &mut Engine| engine.number == number;
        // It is not started again here: the same document could stop it again.
        if state.engine.take_if(this).is_some() && state.request.is_some() {
            state.lost_by(DIED);
        }
    }
}

impl Engine {
    fn send(&self, order: Order) {
        // An engine that has ended is noticed by the thread that listens to it.
        let _ = self.orders.send(order);
    }
}

/// Gives the orders to the engine. The pipe is closed with the last one, which ends
/// the process.
fn give(orders: &Receiver<Order>, mut input: ChildStdin) {
    for order in orders {
        if protocol::write(&mut input, &order, &[]).is_err() {
            return;
        }
    }
}
