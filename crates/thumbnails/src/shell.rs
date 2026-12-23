//! What Explorer asks for: a class (COM) that is given a file as a stream and
//! gives back a bitmap. Given a stream, it runs in a process of its own and
//! cannot take Explorer down.

use std::cell::RefCell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, S_FALSE, S_OK};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl, IStream};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl};
use windows::Win32::UI::Shell::{IThumbnailProvider, IThumbnailProvider_Impl, WTS_ALPHATYPE, WTSAT_RGB};
use windows::core::{BOOL, Error, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

use crate::{picture, second_line};

/// Ours: the installer registers the same.
const CLASS: GUID = GUID::from_u128(0x3e83f000_2caf_4d5c_afa5_aff6816f434a);

/// How many objects there are, and locks: the library stays loaded for them.
static LIVE: AtomicUsize = AtomicUsize::new(0);

struct Live;

impl Live {
    fn new() -> Live {
        LIVE.fetch_add(1, Ordering::SeqCst);
        Live
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

#[implement(IInitializeWithStream, IThumbnailProvider)]
struct Thumbnail {
    file: RefCell<Option<IStream>>,
    _live: Live,
}

impl IInitializeWithStream_Impl for Thumbnail_Impl {
    fn Initialize(&self, stream: Ref<'_, IStream>, _: u32) -> Result<()> {
        *self.file.borrow_mut() = Some(stream.ok()?.clone());
        Ok(())
    }
}

impl IThumbnailProvider_Impl for Thumbnail_Impl {
    fn GetThumbnail(&self, most: u32, bitmap: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        if bitmap.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        let file = self.file.borrow().clone().ok_or(E_FAIL)?;
        let read = |b: &mut [u8]| {
            let mut n = 0;
            // (S_FALSE where the file ends.)
            let r = unsafe { file.Read(b.as_mut_ptr().cast(), b.len() as u32, Some(&mut n)) };
            r.is_ok().then_some(n as usize)
        };
        let p = catch_unwind(AssertUnwindSafe(|| picture(&second_line(read)?).map(|p| p.within(most as usize)))).ok().flatten().ok_or(E_FAIL)?;
        let about = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: p.w as i32,
                // Negative: from the top.
                biHeight: -(p.h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        unsafe {
            let made = CreateDIBSection(None, &about, DIB_RGB_COLORS, &mut bits, None, 0)?;
            if bits.is_null() {
                return Err(Error::from(E_FAIL));
            }
            std::ptr::copy_nonoverlapping(p.bgra.as_ptr(), bits.cast(), p.bgra.len());
            *bitmap = made;
            *alpha = WTSAT_RGB;
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory(Live);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<'_, IUnknown>, kind: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if out.is_null() || kind.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *out = std::ptr::null_mut() };
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let made: IUnknown = Thumbnail { file: RefCell::new(None), _live: Live::new() }.into();
        unsafe { made.query(kind, out).ok() }
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            LIVE.fetch_add(1, Ordering::SeqCst);
        } else {
            LIVE.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
extern "system" fn DllGetClassObject(class: *const GUID, kind: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if class.is_null() || kind.is_null() || out.is_null() {
        return E_POINTER;
    }
    unsafe {
        *out = std::ptr::null_mut();
        if *class != CLASS {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let made: IUnknown = Factory(Live::new()).into();
        made.query(kind, out)
    }
}

#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    if LIVE.load(Ordering::SeqCst) == 0 { S_OK } else { S_FALSE }
}
