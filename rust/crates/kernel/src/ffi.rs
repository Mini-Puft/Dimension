//! Declarations of `cpp/kernel.cpp`. Private to this crate.
use crate::{KernelError, Result};
use std::ffi::c_char;

#[repr(C)]
pub struct ShapePtr {
    _private: [u8; 0],
}
#[repr(C)]
pub struct ClassifierPtr {
    _private: [u8; 0],
}
#[repr(C)]
pub struct OutPtr {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn dk_out_new() -> *mut OutPtr;
    fn dk_out_free(o: *mut OutPtr);
    fn dk_out_f(o: *const OutPtr, len: *mut usize) -> *const f64;
    fn dk_out_n(o: *const OutPtr, len: *mut usize) -> *const i64;
    fn dk_out_err(o: *const OutPtr, len: *mut usize) -> *const u8;

    pub fn dk_free(s: *mut ShapePtr);
    pub fn dk_clone(s: *const ShapePtr) -> *mut ShapePtr;
    pub fn dk_read(path: *const c_char, kind: i32, o: *mut OutPtr) -> *mut ShapePtr;
    pub fn dk_write_step(s: *const ShapePtr, path: *const c_char, o: *mut OutPtr) -> bool;
    pub fn dk_write_brep(s: *const ShapePtr, path: *const c_char, o: *mut OutPtr) -> bool;
    pub fn dk_bbox(s: *const ShapePtr, out: *mut f64, o: *mut OutPtr) -> bool;
    pub fn dk_volume(s: *const ShapePtr, o: *mut OutPtr) -> f64;
    pub fn dk_body(s: *const ShapePtr, heavy: i64, o: *mut OutPtr) -> bool;
    pub fn dk_solid_count(s: *const ShapePtr) -> i64;
    pub fn dk_solid(s: *const ShapePtr, index: i64) -> *mut ShapePtr;
    pub fn dk_hlr(s: *const ShapePtr, eye: *const f64, right: *const f64, deflection: f64, tangent: bool, o: *mut OutPtr) -> bool;
    pub fn dk_mesh(s: *const ShapePtr, deflection: f64, angular: f64, o: *mut OutPtr) -> bool;
    pub fn dk_hlr_poly(s: *const ShapePtr, eye: *const f64, right: *const f64, tangent: bool, o: *mut OutPtr) -> bool;
    pub fn dk_triangles(s: *const ShapePtr, o: *mut OutPtr) -> bool;
    pub fn dk_half_space(at: *const f64, d: *const f64, reach: f64, towards: bool, o: *mut OutPtr) -> *mut ShapePtr;
    pub fn dk_box(origin: *const f64, z: *const f64, x: *const f64, dx: f64, dy: f64, dz: f64, o: *mut OutPtr) -> *mut ShapePtr;
    pub fn dk_boolean(a: *const ShapePtr, b: *const ShapePtr, op: i32, o: *mut OutPtr) -> *mut ShapePtr;
    pub fn dk_moved(s: *const ShapePtr, at: *const f64, axis: *const f64, angle: f64, offset: *const f64, o: *mut OutPtr) -> *mut ShapePtr;
    pub fn dk_compound(parts: *const *const ShapePtr, count: usize, o: *mut OutPtr) -> *mut ShapePtr;
    pub fn dk_face_loops(s: *const ShapePtr, number: i64, o: *mut OutPtr) -> bool;
    pub fn dk_classifier(s: *const ShapePtr, o: *mut OutPtr) -> *mut ClassifierPtr;
    pub fn dk_classifier_free(c: *mut ClassifierPtr);
    pub fn dk_classify(c: *mut ClassifierPtr, p: *const f64, tol: f64) -> i32;
}

/// The numbers and the message a call hands back.
pub struct Out(*mut OutPtr);

impl Drop for Out {
    fn drop(&mut self) {
        unsafe { dk_out_free(self.0) }
    }
}

impl Out {
    pub fn new() -> Out {
        Out(unsafe { dk_out_new() })
    }
    pub fn ptr(&self) -> *mut OutPtr {
        self.0
    }
    fn slice<T>(&self, get: unsafe extern "C" fn(*const OutPtr, *mut usize) -> *const T) -> &[T] {
        let mut len = 0;
        let data = unsafe { get(self.0, &mut len) };
        if len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(data, len) } }
    }
    pub fn f(&self) -> &[f64] {
        self.slice(dk_out_f)
    }
    pub fn n(&self) -> &[i64] {
        self.slice(dk_out_n)
    }
    pub fn error(&self) -> KernelError {
        let text = String::from_utf8_lossy(self.slice(dk_out_err)).into_owned();
        KernelError(if text.is_empty() { "geometry kernel error".into() } else { text })
    }
    pub fn check(&self, ok: bool) -> Result<()> {
        if ok { Ok(()) } else { Err(self.error()) }
    }
}
