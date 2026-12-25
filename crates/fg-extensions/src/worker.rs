//! The process an extension's JavaScript runs in: this program, started again with one word. It does what it is told once
//! and ends. It opens no file and no connection itself, but asks for everything through its output.

use crate::manifest::is_inside;
use crate::wire::{Answer, Ask, Done, Start, send, take};
use glint_win::security::lower_integrity;
use rquickjs::convert::List;
use rquickjs::function::{Function, Opt};
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{ArrayBuffer, CatchResultExt, Context, Ctx, Exception, Module, Object, Runtime, TypedArray, Value};
use std::cell::RefCell;
use std::ffi::OsStr;
use std::io::{self, BufWriter, Read, Write};
use std::rc::Rc;

/// The word this program is started with to be it.
pub(crate) const WORD: &str = "--extension-worker";
/// The most memory the JavaScript gets.
const MEMORY: usize = 256 << 20;
/// The most of the stack it gets, well within the thread's.
const STACK: usize = 1 << 20;

const PRELUDE: &str = include_str!("prelude.js");

/// The way to the program that started this process.
struct Pipe {
    from: Box<dyn Read>,
    to: Box<dyn Write>,
}

impl Pipe {
    /// Asks, and waits for the answer.
    ///
    /// # Errors
    ///
    /// When the other side is gone.
    fn ask(&mut self, what: &Ask, body: &[u8]) -> io::Result<(Answer, Vec<u8>)> {
        send(&mut self.to, what, body)?;
        take(&mut self.from)
    }
}

type Shared = Rc<RefCell<Pipe>>;

/// Runs as that process, if this program was started as one: its exit code.
#[must_use]
pub fn worker() -> Option<i32> {
    (std::env::args_os().nth(1).as_deref() == Some(OsStr::new(WORD))).then(|| {
        if lower_integrity().is_err() {
            return 3;
        }
        // The JavaScript gets a stack whose size is known.
        let thread = std::thread::Builder::new().stack_size(8 << 20);
        let done = thread.spawn(|| serve(io::stdin(), BufWriter::new(io::stdout())));
        match done.map(std::thread::JoinHandle::join) {
            Ok(Ok(Ok(()))) => 0,
            _ => 1,
        }
    })
}

/// Does what it is told first on `from`, and says on `to` how it went.
///
/// # Errors
///
/// When the other side is gone.
pub(crate) fn serve(mut from: impl Read + 'static, to: impl Write + 'static) -> io::Result<()> {
    let (start, _) = take::<Start>(&mut from)?;
    let pipe = Rc::new(RefCell::new(Pipe {
        from: Box::new(from),
        to: Box::new(to),
    }));
    let done = match perform(&start, &pipe) {
        Ok(value) => Done { value, threw: None },
        Err(threw) => Done {
            threw: Some(threw),
            ..Done::default()
        },
    };
    let mut pipe = pipe.borrow_mut();
    send(&mut pipe.to, &Ask::Done(done), &[])
}

/// Runs the function: what it gave back.
///
/// # Errors
///
/// What it threw.
fn perform(start: &Start, pipe: &Shared) -> Result<serde_json::Value, String> {
    let failed = |error: rquickjs::Error| error.to_string();
    let runtime = Runtime::new().map_err(failed)?;
    runtime.set_memory_limit(MEMORY);
    runtime.set_max_stack_size(STACK);
    runtime.set_loader(Inside, Scripts(pipe.clone()));
    let context = Context::full(&runtime).map_err(failed)?;
    context.with(|ctx| call(&ctx, start, pipe).catch(&ctx).map_err(|error| error.to_string()))
}

/// The function's answer as JSON.
///
/// # Errors
///
/// What was thrown on the way.
fn call(ctx: &Ctx<'_>, start: &Start, pipe: &Shared) -> rquickjs::Result<serde_json::Value> {
    let prelude: Function = ctx.eval(PRELUDE)?;
    prelude.call::<_, ()>((ask(ctx, pipe)?, &start.language))?;
    let source = script(ctx, &start.main, pipe)?;
    let (module, running) = Module::declare(ctx.clone(), start.main.as_str(), source)?.eval()?;
    running.finish::<()>()?;
    let missing = || Exception::throw_message(ctx, &["there is no function ", &start.table, ".", &start.id].concat());
    let table: Option<Object> = module.get(start.table.as_str())?;
    let table = table.ok_or_else(missing)?;
    let function: Option<Function> = table.get(start.id.as_str())?;
    let function = function.ok_or_else(missing)?;
    let context: Value = ctx.json_parse(start.context.to_string())?;
    let given: rquickjs::promise::MaybePromise = function.call((context,))?;
    let given: Value = given.finish()?;
    let text = match ctx.json_stringify(given)? {
        Some(text) => text.to_string()?,
        None => return Ok(serde_json::Value::Null),
    };
    serde_json::from_str(&text).map_err(|error| Exception::throw_message(ctx, &error.to_string()))
}

/// The one function that leads out of the JavaScript: a question as JSON and a body, for an answer as JSON and a body.
///
/// # Errors
///
/// When the engine has no memory for it.
fn ask<'js>(ctx: &Ctx<'js>, pipe: &Shared) -> rquickjs::Result<Function<'js>> {
    let pipe = pipe.clone();
    let asked = move |ctx: Ctx<'js>,
                      what: String,
                      body: Opt<Value<'js>>|
          -> rquickjs::Result<List<(String, ArrayBuffer<'js>)>> {
        let failed = |why: &str| Exception::throw_message(&ctx, why);
        let what: Ask = serde_json::from_str(&what).map_err(|error| failed(&error.to_string()))?;
        if matches!(what, Ask::Done(_)) {
            return Err(failed("not a question"));
        }
        let body = body.0.and_then(|body| TypedArray::<u8>::from_value(body).ok());
        let bytes = match &body {
            // SAFETY: nothing of the JavaScript runs, and so nothing changes or frees them, until they are sent.
            Some(body) => unsafe { body.as_bytes() }.unwrap_or_default(),
            None => &[],
        };
        let answered = pipe.borrow_mut().ask(&what, bytes);
        let (answer, bytes) = answered.map_err(|error| failed(&error.to_string()))?;
        let answer = serde_json::to_string(&answer).map_err(|error| failed(&error.to_string()))?;
        Ok(List((answer, ArrayBuffer::new(ctx.clone(), bytes)?)))
    };
    Function::new(ctx.clone(), asked)
}

/// The text of the extension's script `name`.
///
/// # Errors
///
/// When there is none.
fn script(ctx: &Ctx<'_>, name: &str, pipe: &Shared) -> rquickjs::Result<String> {
    let failed = |why: &str| Exception::throw_message(ctx, &[name, ": ", why].concat());
    let answered = pipe.borrow_mut().ask(&Ask::Script(name.into()), &[]);
    match answered.map_err(|error| failed(&error.to_string()))? {
        (Answer::Here(_), bytes) => String::from_utf8(bytes).map_err(|_| failed("not UTF-8")),
        (Answer::No(why), _) => Err(failed(&why)),
    }
}

/// Finds a script from another by the way between them, which stays in the extension's folder.
struct Inside;

impl Resolver for Inside {
    fn resolve<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        beside(base, name)
            .ok_or_else(|| Exception::throw_message(ctx, &["not a script of this extension: ", name].concat()))
    }
}

/// Where `name` leads from the script `base`. None where it leaves the folder, or starts at none.
pub(crate) fn beside(base: &str, name: &str) -> Option<String> {
    if !name.starts_with("./") && !name.starts_with("../") {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in name.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/")).filter(|name| is_inside(name))
}

/// Reads the scripts another one imports.
struct Scripts(Shared);

impl Loader for Scripts {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        Module::declare(ctx.clone(), name, script(ctx, name, &self.0)?)
    }
}
