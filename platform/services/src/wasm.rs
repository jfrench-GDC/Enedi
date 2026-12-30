//! wasm32 C ABI so Node can call the JSON bridge without a second decision crate.

#[cfg(target_arch = "wasm32")]
mod abi {
    use std::cell::RefCell;

    thread_local! {
        static LAST: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    #[no_mangle]
    pub extern "C" fn enedi_alloc(size: usize) -> *mut u8 {
        let mut buf = Vec::<u8>::with_capacity(size);
        let ptr = buf.as_mut_ptr();
        std::mem::forget(buf);
        ptr
    }

    #[no_mangle]
    pub extern "C" fn enedi_dealloc(ptr: *mut u8, size: usize) {
        if ptr.is_null() {
            return;
        }
        unsafe {
            let _ = Vec::from_raw_parts(ptr, 0, size);
        }
    }

    /// `package` is the uploaded package the request is about, read where Node
    /// wrote it, so a package near the size limit is not copied into the JSON.
    /// Null for a request with no package.
    #[no_mangle]
    pub extern "C" fn enedi_call(
        ptr: *const u8,
        len: usize,
        package: *const u8,
        package_len: usize,
    ) -> usize {
        let input = if ptr.is_null() || len == 0 {
            "{}"
        } else {
            unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr, len)).unwrap_or("{}") }
        };
        let package = (!package.is_null())
            .then(|| unsafe { std::slice::from_raw_parts(package, package_len) });
        let output = crate::bridge::call_json(input, package);
        LAST.with(|slot| {
            let mut bytes = output.into_bytes();
            let n = bytes.len();
            *slot.borrow_mut() = std::mem::take(&mut bytes);
            n
        })
    }

    #[no_mangle]
    pub extern "C" fn enedi_result_ptr() -> *const u8 {
        LAST.with(|slot| slot.borrow().as_ptr())
    }
}
