//! Shared QuickJS-ng helpers (the Qt port's JsStack.{h,cpp} and the small wrappers of CustomJs/Pine). The engine is
//! QuickJS-ng as bundled by the `rquickjs-sys` crate (MIT), used through its raw C API exactly as the Qt code uses
//! third_party/quickjs-ng.
//!
//! Stacks: QuickJS measures its stack from the thread that made the runtime, so every runtime here lives on a thread
//! made for it with a 16 MB stack (JS limit 8 MB, about 8000 nested JS calls, as the Qt app on the macOS main thread):
//! - custom indicators: one long-lived "custom-js" thread owns every file's runtime (the Qt GUI thread's role);
//!   calc from any other thread is sent there and waits ([`on_js_thread`]);
//! - Pine: each run on a fresh thread ([`with_big_stack`]).
#![allow(clippy::missing_safety_doc)]
use rquickjs_sys as q;
use std::ffi::CString;
use std::sync::mpsc;
use std::sync::OnceLock;

pub use q::{JSContext, JSRuntime, JSValue};

pub const STACK_SIZE: usize = 16 << 20;
pub const JS_STACK_LIMIT: usize = 8 << 20;

pub const UNDEFINED: JSValue = q::JS_UNDEFINED;
pub const NULL: JSValue = q::JS_NULL;
pub const EXCEPTION: JSValue = q::JS_EXCEPTION;

#[inline]
pub fn bool_val(b: bool) -> JSValue {
    if b {
        q::JS_TRUE
    } else {
        q::JS_FALSE
    }
}
#[inline]
pub fn num_val(d: f64) -> JSValue {
    q::JS_NewFloat64(d)
}
#[inline]
pub fn int_val(i: i32) -> JSValue {
    q::JS_MKVAL(q::JS_TAG_INT, i)
}
#[inline]
pub unsafe fn is_exception(v: JSValue) -> bool {
    q::JS_IsException(v)
}

/// An owned JSValue (freed when it goes out of scope).
pub struct Js {
    pub ctx: *mut JSContext,
    pub v: JSValue,
}
impl Js {
    pub fn new(ctx: *mut JSContext, v: JSValue) -> Js {
        Js { ctx, v }
    }
    pub fn get(&self) -> JSValue {
        self.v
    }
    pub fn release(mut self) -> JSValue {
        let v = self.v;
        self.v = UNDEFINED;
        v
    }
    pub fn exception(&self) -> bool {
        unsafe { q::JS_IsException(self.v) }
    }
}
impl Drop for Js {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { q::JS_FreeValue(self.ctx, self.v) };
        }
    }
}

/// String(v); "" when that throws (the exception is dropped).
pub unsafe fn to_string(ctx: *mut JSContext, v: JSValue) -> String {
    let mut len: usize = 0;
    let p = q::JS_ToCStringLen(ctx, &mut len, v);
    if p.is_null() {
        q::JS_FreeValue(ctx, q::JS_GetException(ctx));
        return String::new();
    }
    let s = String::from_utf8_lossy(std::slice::from_raw_parts(p as *const u8, len)).into_owned();
    q::JS_FreeCString(ctx, p);
    s
}
pub unsafe fn atom_name(ctx: *mut JSContext, a: q::JSAtom) -> String {
    let mut len: usize = 0;
    let p = q::JS_AtomToCStringLen(ctx, &mut len as *mut usize as *mut _, a);
    if p.is_null() {
        q::JS_FreeValue(ctx, q::JS_GetException(ctx));
        return String::new();
    }
    let s = String::from_utf8_lossy(std::slice::from_raw_parts(p as *const u8, len)).into_owned();
    q::JS_FreeCString(ctx, p);
    s
}
pub unsafe fn new_string(ctx: *mut JSContext, s: &str) -> JSValue {
    q::JS_NewStringLen(ctx, s.as_ptr() as *const _, s.len() as _)
}
pub fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}
pub unsafe fn get_prop(ctx: *mut JSContext, obj: JSValue, name: &str) -> JSValue {
    let c = cstr(name);
    q::JS_GetPropertyStr(ctx, obj, c.as_ptr())
}
pub unsafe fn set_prop(ctx: *mut JSContext, obj: JSValue, name: &str, v: JSValue) {
    let c = cstr(name);
    q::JS_SetPropertyStr(ctx, obj, c.as_ptr(), v);
}
pub unsafe fn define_prop(ctx: *mut JSContext, obj: JSValue, name: &str, v: JSValue) -> i32 {
    let c = cstr(name);
    q::JS_DefinePropertyValueStr(ctx, obj, c.as_ptr(), v, q::JS_PROP_C_W_E as i32)
}
/// Evaluates a global script (an exception value when it throws).
pub unsafe fn eval_global(ctx: *mut JSContext, src: &str, name: &str) -> JSValue {
    let code = cstr(src);
    let n = cstr(name);
    q::JS_Eval(ctx, code.as_ptr(), src.len() as _, n.as_ptr(), q::JS_EVAL_TYPE_GLOBAL as i32)
}
pub unsafe fn eval_bytes(ctx: *mut JSContext, src: &[u8], name: &str, flags: u32) -> JSValue {
    // JS_Eval needs a NUL after the text
    let mut buf = Vec::with_capacity(src.len() + 1);
    buf.extend_from_slice(src);
    buf.push(0);
    let n = cstr(name);
    q::JS_Eval(ctx, buf.as_ptr() as *const _, src.len() as _, n.as_ptr(), flags as i32)
}
pub type NativeMagic = unsafe extern "C" fn(*mut JSContext, JSValue, i32, *mut JSValue, i32) -> JSValue;
pub type Native = unsafe extern "C" fn(*mut JSContext, JSValue, i32, *mut JSValue) -> JSValue;
pub unsafe fn new_fn_magic(ctx: *mut JSContext, f: NativeMagic, name: &str, length: i32, magic: i32) -> JSValue {
    let n = cstr(name);
    // JS_NewCFunctionMagic: the magic signature passed as a JSCFunction (as the C inline does)
    let generic: Native = std::mem::transmute::<NativeMagic, Native>(f);
    q::JS_NewCFunction2(ctx, Some(generic), n.as_ptr(), length, q::JSCFunctionEnum_JS_CFUNC_generic_magic, magic)
}
pub unsafe fn new_fn(ctx: *mut JSContext, f: Native, name: &str, length: i32) -> JSValue {
    let n = cstr(name);
    q::JS_NewCFunction2(ctx, Some(f), n.as_ptr(), length, q::JSCFunctionEnum_JS_CFUNC_generic, 0)
}
pub unsafe fn throw_plain(ctx: *mut JSContext, msg: &str) -> JSValue {
    let f = cstr("%s");
    let m = cstr(msg);
    q::JS_ThrowPlainError(ctx, f.as_ptr(), m.as_ptr())
}
pub unsafe fn throw_range(ctx: *mut JSContext, msg: &str) -> JSValue {
    let f = cstr("%s");
    let m = cstr(msg);
    q::JS_ThrowRangeError(ctx, f.as_ptr(), m.as_ptr())
}
pub unsafe fn throw_type(ctx: *mut JSContext, msg: &str) -> JSValue {
    let f = cstr("%s");
    let m = cstr(msg);
    q::JS_ThrowTypeError(ctx, f.as_ptr(), m.as_ptr())
}
pub unsafe fn throw_internal(ctx: *mut JSContext, msg: &str) -> JSValue {
    let f = cstr("%s");
    let m = cstr(msg);
    q::JS_ThrowInternalError(ctx, f.as_ptr(), m.as_ptr())
}
pub unsafe fn throw_reference(ctx: *mut JSContext, msg: &str) -> JSValue {
    let f = cstr("%s");
    let m = cstr(msg);
    q::JS_ThrowReferenceError(ctx, f.as_ptr(), m.as_ptr())
}
pub unsafe fn new_array_from(ctx: *mut JSContext, mut v: Vec<JSValue>) -> JSValue {
    q::JS_NewArrayFrom(ctx, v.len() as i32, v.as_mut_ptr())
}

/// Runs `f` on a new thread with a 16 MB stack and waits for it (the Qt app's withJsStack, always on its own thread:
/// Rust's worker threads have 2 MB).
pub fn with_big_stack<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let h = std::thread::Builder::new().name("js-stack".into()).stack_size(STACK_SIZE).spawn(f).expect("js thread");
    match h.join() {
        Ok(r) => r,
        Err(p) => std::panic::resume_unwind(p),
    }
}

type Job = Box<dyn FnOnce() + Send>;
fn js_thread() -> &'static (mpsc::Sender<Job>, std::thread::ThreadId) {
    static T: OnceLock<(mpsc::Sender<Job>, std::thread::ThreadId)> = OnceLock::new();
    T.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let h = std::thread::Builder::new()
            .name("custom-js".into())
            .stack_size(STACK_SIZE)
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    // a panic in one job must not stop the thread every custom indicator runs on
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                }
            })
            .expect("custom-js thread");
        (tx, h.thread().id())
    })
}
pub fn is_js_thread() -> bool {
    js_thread().1 == std::thread::current().id()
}
/// Runs `f` on the custom indicators' JS thread and waits for it (directly when already there: nested calls).
pub fn on_js_thread<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> anyhow::Result<R> {
    if is_js_thread() {
        return Ok(f());
    }
    let (tx, rx) = mpsc::channel();
    let job: Job = Box::new(move || {
        let _ = tx.send(f());
    });
    js_thread().0.send(job).map_err(|_| anyhow::anyhow!("the JavaScript thread is gone"))?;
    rx.recv().map_err(|_| anyhow::anyhow!("the custom indicator stopped with an internal error"))
}
/// Queues `f` on the JS thread without waiting (freeing a runtime from any thread).
pub fn post_js_thread(f: impl FnOnce() + Send + 'static) {
    if is_js_thread() {
        f();
    } else {
        let _ = js_thread().0.send(Box::new(f));
    }
}
