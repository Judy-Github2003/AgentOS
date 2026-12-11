//! One fixed, in-process Gum test. It has no target-selection or injection interface.
use std::ffi::{CStr, c_char, c_int, c_void};
use std::hint::black_box;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

type Handle = *mut c_void;
type Callback = unsafe extern "C" fn(Handle, Handle);

#[link(name = "frida-gum", kind = "static")]
unsafe extern "C" {
    fn gum_init_embedded();
    fn gum_deinit_embedded();
    fn gum_process_enumerate_modules(
        callback: unsafe extern "C" fn(Handle, Handle) -> c_int,
        state: Handle,
    );
    fn gum_module_get_name(module: Handle) -> *const c_char;
    fn gum_memory_read_into(address: *const u8, length: usize, buffer: *mut u8) -> usize;
    fn gum_interceptor_obtain() -> Handle;
    fn gum_make_call_listener(
        enter: Callback,
        leave: Callback,
        data: Handle,
        free: Option<unsafe extern "C" fn(Handle)>,
    ) -> Handle;
    fn gum_interceptor_attach(
        interceptor: Handle,
        address: Handle,
        listener: Handle,
        options: *const c_void,
    ) -> c_int;
    fn gum_interceptor_detach(interceptor: Handle, listener: Handle);
    fn gum_invocation_context_get_return_value(context: Handle) -> Handle;
    fn _frida_g_object_unref(object: Handle);
}

static ENTRIES: AtomicUsize = AtomicUsize::new(0);
static RETURNS: AtomicUsize = AtomicUsize::new(0);
static ORDER_OK: AtomicBool = AtomicBool::new(true);
static MODULES: AtomicUsize = AtomicUsize::new(0);
static OWN_MODULE: AtomicBool = AtomicBool::new(false);
static TEXT: &[u8] = b"AgentOS/Gum/self-fixture";
const EXPECTED: [usize; 3] = [7, 13, 22];

unsafe extern "C" fn module(module: Handle, _: Handle) -> c_int {
    MODULES.fetch_add(1, SeqCst);
    let name = unsafe { gum_module_get_name(module) };
    if !name.is_null() && unsafe { CStr::from_ptr(name) }.to_bytes() == b"gum-self" {
        OWN_MODULE.store(true, SeqCst);
    }
    1
}
unsafe extern "C" fn enter(_: Handle, _: Handle) {
    ENTRIES.fetch_add(1, SeqCst);
}
unsafe extern "C" fn leave(context: Handle, _: Handle) {
    let index = RETURNS.fetch_add(1, SeqCst);
    let value = unsafe { gum_invocation_context_get_return_value(context) } as usize;
    if EXPECTED.get(index) != Some(&value) {
        ORDER_OK.store(false, SeqCst);
    }
}

#[inline(never)]
extern "C" fn synthetic_value(x: usize) -> usize {
    black_box(x).wrapping_mul(3).wrapping_add(1)
}

fn main() {
    assert_eq!(std::env::args_os().len(), 1);
    // The FFI is used only on this process, the known function, and the fixed static slice.
    unsafe {
        gum_init_embedded();
        gum_process_enumerate_modules(module, ptr::null_mut());
        assert!(OWN_MODULE.load(SeqCst));
        let mut copy = vec![0u8; TEXT.len()];
        assert_eq!(
            gum_memory_read_into(TEXT.as_ptr(), TEXT.len(), copy.as_mut_ptr()),
            TEXT.len()
        );
        assert_eq!(copy, TEXT);
        let gum = gum_interceptor_obtain();
        let listener = gum_make_call_listener(enter, leave, ptr::null_mut(), None);
        assert!(!gum.is_null() && !listener.is_null());
        assert_eq!(
            gum_interceptor_attach(
                gum,
                synthetic_value as *const () as Handle,
                listener,
                ptr::null()
            ),
            0
        );
        let call = black_box(synthetic_value as extern "C" fn(usize) -> usize);
        assert_eq!([call(2), call(4), call(7)], EXPECTED);
        gum_interceptor_detach(gum, listener);
        assert_eq!(call(2), 7);
        assert_eq!(ENTRIES.load(SeqCst), 3);
        assert_eq!(RETURNS.load(SeqCst), 3);
        assert!(ORDER_OK.load(SeqCst));
        _frida_g_object_unref(listener);
        _frida_g_object_unref(gum);
        gum_deinit_embedded();
    }
    println!(
        "{{\"modules\":{},\"own_module\":true,\"entries\":3,\"returns\":[7,13,22],\"known_bytes\":{},\"detach_verified\":true}}",
        MODULES.load(SeqCst),
        TEXT.len()
    );
}
