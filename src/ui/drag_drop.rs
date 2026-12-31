use std::path::Path;

#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Mutex;

    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FormatEtc {
        cf_format: u16,
        ptd: *mut c_void,
        dw_aspect: u32,
        lindex: i32,
        tymed: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct StgMedium {
        tymed: u32,
        data: *mut c_void,
        p_unk_for_release: *mut c_void,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DropFiles {
        p_files: u32,
        pt_x: i32,
        pt_y: i32,
        f_nc: i32,
        f_wide: i32,
    }

    const IID_IUNKNOWN: Guid = Guid {
        data1: 0x0000_0000,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IDROPSOURCE: Guid = Guid {
        data1: 0x0000_0121,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IDATAOBJECT: Guid = Guid {
        data1: 0x0000_010E,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IENUMFORMATETC: Guid = Guid {
        data1: 0x0000_0103,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;
    const E_POINTER: i32 = 0x8000_4003u32 as i32;
    const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
    const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
    const E_OUTOFMEMORY: i32 = 0x8007_000Eu32 as i32;
    const DV_E_FORMATETC: i32 = 0x8004_0064u32 as i32;
    const OLE_E_ADVISENOTSUPPORTED: i32 = 0x8004_0003u32 as i32;
    const DATA_S_SAMEFORMATETC: i32 = 0x0004_0130;

    const DRAGDROP_S_DROP: i32 = 0x0004_0100;
    const DRAGDROP_S_CANCEL: i32 = 0x0004_0101;
    const DRAGDROP_S_USEDEFAULTCURSORS: i32 = 0x0004_0102;
    const DROPEFFECT_COPY: u32 = 1;
    const DROPEFFECT_LINK: u32 = 4;

    const CF_HDROP: u16 = 15;
    const DVASPECT_CONTENT: u32 = 1;
    const TYMED_HGLOBAL: u32 = 1;
    const DATADIR_GET: u32 = 1;
    const GMEM_MOVEABLE_ZEROINIT: u32 = 0x0042;

    const MK_LBUTTON: u32 = 0x0001;
    const MK_RBUTTON: u32 = 0x0002;
    const MK_MBUTTON: u32 = 0x0010;
    const VK_LBUTTON: i32 = 0x01;
    const VK_ESCAPE: i32 = 0x1B;
    const WM_LBUTTONUP: u32 = 0x0202;

    struct PendingDrag {
        path: PathBuf,
        hwnd: usize,
    }

    static PENDING_DRAG: Mutex<Option<PendingDrag>> = Mutex::new(None);
    static DRAG_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

    struct DragGuard;

    impl Drop for DragGuard {
        fn drop(&mut self) {
            DRAG_IN_PROGRESS.store(false, Ordering::Release);
        }
    }

    pub fn is_drag_in_progress() -> bool {
        DRAG_IN_PROGRESS.load(Ordering::Acquire)
    }

    #[inline]
    fn hdrop_format() -> FormatEtc {
        FormatEtc {
            cf_format: CF_HDROP,
            ptd: ptr::null_mut(),
            dw_aspect: DVASPECT_CONTENT,
            lindex: -1,
            tymed: TYMED_HGLOBAL,
        }
    }

    #[inline]
    fn is_hdrop_match(fmt: &FormatEtc) -> bool {
        fmt.cf_format == CF_HDROP
            && fmt.dw_aspect == DVASPECT_CONTENT
            && (fmt.tymed & TYMED_HGLOBAL) != 0
    }

    // ===== Pure In-Memory COM `IEnumFORMATETC` (single CF_HDROP entry) =====
    #[repr(C)]
    struct EnumFormatEtcVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        next: unsafe extern "system" fn(*mut c_void, u32, *mut FormatEtc, *mut u32) -> i32,
        skip: unsafe extern "system" fn(*mut c_void, u32) -> i32,
        reset: unsafe extern "system" fn(*mut c_void) -> i32,
        clone: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
    }

    #[repr(C)]
    struct SingleFormatEnum {
        vtbl: *const EnumFormatEtcVtbl,
        refs: AtomicU32,
        done: AtomicBool,
    }

    static ENUM_FORMAT_ETC_VTBL: EnumFormatEtcVtbl = EnumFormatEtcVtbl {
        query_interface: ef_query_interface,
        add_ref: ef_add_ref,
        release: ef_release,
        next: ef_next,
        skip: ef_skip,
        reset: ef_reset,
        clone: ef_clone,
    };

    unsafe extern "system" fn ef_query_interface(
        this: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32 {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        let iid = *riid;
        if iid == IID_IUNKNOWN || iid == IID_IENUMFORMATETC {
            *ppv = this;
            ef_add_ref(this);
            S_OK
        } else {
            *ppv = ptr::null_mut();
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn ef_add_ref(this: *mut c_void) -> u32 {
        let obj = &*(this as *const SingleFormatEnum);
        obj.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn ef_release(this: *mut c_void) -> u32 {
        let obj = &*(this as *const SingleFormatEnum);
        let prev = obj.refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            drop(Box::from_raw(this as *mut SingleFormatEnum));
            0
        } else {
            prev - 1
        }
    }

    unsafe extern "system" fn ef_next(
        this: *mut c_void,
        celt: u32,
        rgelt: *mut FormatEtc,
        pcelt_fetched: *mut u32,
    ) -> i32 {
        if rgelt.is_null() {
            return E_POINTER;
        }
        let obj = &*(this as *const SingleFormatEnum);
        if celt == 0 {
            if !pcelt_fetched.is_null() {
                *pcelt_fetched = 0;
            }
            return S_OK;
        }
        if !obj.done.swap(true, Ordering::AcqRel) {
            *rgelt = hdrop_format();
            if !pcelt_fetched.is_null() {
                *pcelt_fetched = 1;
            }
            if celt == 1 { S_OK } else { S_FALSE }
        } else {
            if !pcelt_fetched.is_null() {
                *pcelt_fetched = 0;
            }
            S_FALSE
        }
    }

    unsafe extern "system" fn ef_skip(this: *mut c_void, celt: u32) -> i32 {
        let obj = &*(this as *const SingleFormatEnum);
        if celt == 0 {
            return S_OK;
        }
        if !obj.done.swap(true, Ordering::AcqRel) && celt == 1 {
            S_OK
        } else {
            S_FALSE
        }
    }

    unsafe extern "system" fn ef_reset(this: *mut c_void) -> i32 {
        let obj = &*(this as *const SingleFormatEnum);
        obj.done.store(false, Ordering::Release);
        S_OK
    }

    unsafe extern "system" fn ef_clone(this: *mut c_void, pp_enum: *mut *mut c_void) -> i32 {
        if pp_enum.is_null() {
            return E_POINTER;
        }
        let obj = &*(this as *const SingleFormatEnum);
        let cloned = Box::into_raw(Box::new(SingleFormatEnum {
            vtbl: &ENUM_FORMAT_ETC_VTBL,
            refs: AtomicU32::new(1),
            done: AtomicBool::new(obj.done.load(Ordering::Acquire)),
        }));
        *pp_enum = cloned as *mut c_void;
        S_OK
    }

    // ===== Pure In-Memory COM `IDataObject` (CF_HDROP, zero Shell RPC handlers) =====
    #[repr(C)]
    struct DataObjectVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> i32,
        get_data_here: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> i32,
        query_get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc) -> i32,
        get_canonical_format_etc:
            unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut FormatEtc) -> i32,
        set_data:
            unsafe extern "system" fn(*mut c_void, *const FormatEtc, *const StgMedium, i32) -> i32,
        enum_format_etc: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32,
        d_advise: unsafe extern "system" fn(
            *mut c_void,
            *const FormatEtc,
            u32,
            *mut c_void,
            *mut u32,
        ) -> i32,
        d_unadvise: unsafe extern "system" fn(*mut c_void, u32) -> i32,
        enum_d_advise: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
    }

    #[repr(C)]
    struct CfHdropDataObject {
        vtbl: *const DataObjectVtbl,
        refs: AtomicU32,
        wide_paths: Vec<u16>, // single path terminated with double NUL (\0\0)
    }

    static DATA_OBJECT_VTBL: DataObjectVtbl = DataObjectVtbl {
        query_interface: do_query_interface,
        add_ref: do_add_ref,
        release: do_release,
        get_data: do_get_data,
        get_data_here: do_get_data_here,
        query_get_data: do_query_get_data,
        get_canonical_format_etc: do_get_canonical_format_etc,
        set_data: do_set_data,
        enum_format_etc: do_enum_format_etc,
        d_advise: do_d_advise,
        d_unadvise: do_d_unadvise,
        enum_d_advise: do_enum_d_advise,
    };

    impl CfHdropDataObject {
        fn new_raw(path: &Path) -> *mut c_void {
            let mut wide: Vec<u16> = std::ffi::OsStr::new(&clean_win_path(path))
                .encode_wide()
                .collect();
            wide.push(0);
            wide.push(0); // double null terminator required by DROPFILES
            Box::into_raw(Box::new(Self {
                vtbl: &DATA_OBJECT_VTBL,
                refs: AtomicU32::new(1),
                wide_paths: wide,
            })) as *mut c_void
        }
    }

    unsafe extern "system" fn do_query_interface(
        this: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32 {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        let iid = *riid;
        if iid == IID_IUNKNOWN || iid == IID_IDATAOBJECT {
            *ppv = this;
            do_add_ref(this);
            S_OK
        } else {
            *ppv = ptr::null_mut();
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn do_add_ref(this: *mut c_void) -> u32 {
        let obj = &*(this as *const CfHdropDataObject);
        obj.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn do_release(this: *mut c_void) -> u32 {
        let obj = &*(this as *const CfHdropDataObject);
        let prev = obj.refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            drop(Box::from_raw(this as *mut CfHdropDataObject));
            0
        } else {
            prev - 1
        }
    }

    unsafe extern "system" fn do_get_data(
        this: *mut c_void,
        pformatetc_in: *const FormatEtc,
        pmedium: *mut StgMedium,
    ) -> i32 {
        if pformatetc_in.is_null() || pmedium.is_null() {
            return E_POINTER;
        }
        *pmedium = StgMedium {
            tymed: 0,
            data: ptr::null_mut(),
            p_unk_for_release: ptr::null_mut(),
        };
        if !is_hdrop_match(&*pformatetc_in) {
            return DV_E_FORMATETC;
        }

        let obj = &*(this as *const CfHdropDataObject);
        let header_size = std::mem::size_of::<DropFiles>();
        let path_bytes = obj.wide_paths.len() * std::mem::size_of::<u16>();
        let total_bytes = header_size + path_bytes;

        let hmem = GlobalAlloc(GMEM_MOVEABLE_ZEROINIT, total_bytes);
        if hmem.is_null() {
            return E_OUTOFMEMORY;
        }
        let locked = GlobalLock(hmem) as *mut u8;
        if locked.is_null() {
            GlobalFree(hmem);
            return E_OUTOFMEMORY;
        }

        let header = DropFiles {
            p_files: header_size as u32,
            pt_x: 0,
            pt_y: 0,
            f_nc: 0,
            f_wide: 1,
        };
        ptr::write_unaligned(locked as *mut DropFiles, header);
        ptr::copy_nonoverlapping(
            obj.wide_paths.as_ptr() as *const u8,
            locked.add(header_size),
            path_bytes,
        );
        GlobalUnlock(hmem);

        *pmedium = StgMedium {
            tymed: TYMED_HGLOBAL,
            data: hmem,
            p_unk_for_release: ptr::null_mut(),
        };
        S_OK
    }

    unsafe extern "system" fn do_get_data_here(
        _this: *mut c_void,
        _pformatetc: *const FormatEtc,
        _pmedium: *mut StgMedium,
    ) -> i32 {
        E_NOTIMPL
    }

    unsafe extern "system" fn do_query_get_data(
        _this: *mut c_void,
        pformatetc: *const FormatEtc,
    ) -> i32 {
        if pformatetc.is_null() {
            return E_POINTER;
        }
        if is_hdrop_match(&*pformatetc) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    unsafe extern "system" fn do_get_canonical_format_etc(
        _this: *mut c_void,
        pformatetc_in: *const FormatEtc,
        pformatetc_out: *mut FormatEtc,
    ) -> i32 {
        if pformatetc_in.is_null() || pformatetc_out.is_null() {
            return E_POINTER;
        }
        let mut out = *pformatetc_in;
        out.ptd = ptr::null_mut();
        *pformatetc_out = out;
        DATA_S_SAMEFORMATETC
    }

    unsafe extern "system" fn do_set_data(
        _this: *mut c_void,
        _pformatetc: *const FormatEtc,
        _pmedium: *const StgMedium,
        _f_release: i32,
    ) -> i32 {
        E_NOTIMPL
    }

    unsafe extern "system" fn do_enum_format_etc(
        _this: *mut c_void,
        dw_direction: u32,
        pp_enum_format_etc: *mut *mut c_void,
    ) -> i32 {
        if pp_enum_format_etc.is_null() {
            return E_POINTER;
        }
        if dw_direction != DATADIR_GET {
            *pp_enum_format_etc = ptr::null_mut();
            return E_NOTIMPL;
        }
        let enumerator = Box::into_raw(Box::new(SingleFormatEnum {
            vtbl: &ENUM_FORMAT_ETC_VTBL,
            refs: AtomicU32::new(1),
            done: AtomicBool::new(false),
        }));
        *pp_enum_format_etc = enumerator as *mut c_void;
        S_OK
    }

    unsafe extern "system" fn do_d_advise(
        _this: *mut c_void,
        _pformatetc: *const FormatEtc,
        _advf: u32,
        _p_adv_sink: *mut c_void,
        _pdw_connection: *mut u32,
    ) -> i32 {
        OLE_E_ADVISENOTSUPPORTED
    }

    unsafe extern "system" fn do_d_unadvise(_this: *mut c_void, _dw_connection: u32) -> i32 {
        OLE_E_ADVISENOTSUPPORTED
    }

    unsafe extern "system" fn do_enum_d_advise(
        _this: *mut c_void,
        pp_enum_advise: *mut *mut c_void,
    ) -> i32 {
        if !pp_enum_advise.is_null() {
            *pp_enum_advise = ptr::null_mut();
        }
        OLE_E_ADVISENOTSUPPORTED
    }

    // ===== COM `IDropSource` with fail-safe key-state cancellation =====
    #[repr(C)]
    struct DropSourceVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        query_continue_drag: unsafe extern "system" fn(*mut c_void, i32, u32) -> i32,
        give_feedback: unsafe extern "system" fn(*mut c_void, u32) -> i32,
    }

    #[repr(C)]
    struct DropSource {
        vtbl: *const DropSourceVtbl,
        refs: AtomicU32,
    }

    static DROP_SOURCE_VTBL: DropSourceVtbl = DropSourceVtbl {
        query_interface: ds_query_interface,
        add_ref: ds_add_ref,
        release: ds_release,
        query_continue_drag: ds_query_continue_drag,
        give_feedback: ds_give_feedback,
    };

    unsafe extern "system" fn ds_query_interface(
        this: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32 {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        let iid = *riid;
        if iid == IID_IUNKNOWN || iid == IID_IDROPSOURCE {
            *ppv = this;
            ds_add_ref(this);
            S_OK
        } else {
            *ppv = ptr::null_mut();
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn ds_add_ref(this: *mut c_void) -> u32 {
        let obj = &*(this as *const DropSource);
        obj.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn ds_release(this: *mut c_void) -> u32 {
        let obj = &*(this as *const DropSource);
        let prev = obj.refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            drop(Box::from_raw(this as *mut DropSource));
            0
        } else {
            prev - 1
        }
    }

    unsafe extern "system" fn ds_query_continue_drag(
        _this: *mut c_void,
        f_escape_pressed: i32,
        grf_key_state: u32,
    ) -> i32 {
        let esc_down = (GetAsyncKeyState(VK_ESCAPE) as u16 & 0x8000) != 0;
        if f_escape_pressed != 0 || (grf_key_state & (MK_RBUTTON | MK_MBUTTON)) != 0 || esc_down {
            return DRAGDROP_S_CANCEL;
        }
        let lmb_down = (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) != 0;
        if (grf_key_state & MK_LBUTTON) == 0 || !lmb_down {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    unsafe extern "system" fn ds_give_feedback(_this: *mut c_void, _dw_effect: u32) -> i32 {
        DRAGDROP_S_USEDEFAULTCURSORS
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn OleInitialize(pv_reserved: *mut c_void) -> i32;
        fn OleUninitialize();
        fn RevokeDragDrop(hwnd: *mut c_void) -> i32;
        fn DoDragDrop(
            p_data_obj: *mut c_void,
            p_drop_source: *mut c_void,
            dw_ok_effects: u32,
            pdw_effect: *mut u32,
        ) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn ReleaseCapture() -> i32;
        fn GetCapture() -> *mut c_void;
        fn GetFocus() -> *mut c_void;
        fn GetAsyncKeyState(vkey: i32) -> i16;
        fn PostMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn SetTimer(
            hwnd: *mut c_void,
            n_id_event: usize,
            u_elapse: u32,
            lp_timer_func: Option<unsafe extern "system" fn(*mut c_void, u32, usize, u32)>,
        ) -> usize;
        fn KillTimer(hwnd: *mut c_void, u_id_event: usize) -> i32;
    }

    fn clean_win_path(p: &Path) -> String {
        let s = p.to_string_lossy().to_string();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            stripped.to_string()
        } else {
            s
        }
    }

    unsafe fn run_ole_file_drag(path: &Path, hwnd: *mut c_void) {
        if !path.exists() {
            return;
        }

        // Critical: revoke `baseview`'s buggy IDropTarget (`*(*medium.u).hGlobal()` crash!)
        // before entering DoDragDrop so hovering our own plugin window can never corrupt memory
        // or freeze FL Studio inside OLE's modal loop.
        if !hwnd.is_null() {
            let _ = RevokeDragDrop(hwnd);
        }

        let ole_hr = OleInitialize(ptr::null_mut());
        let should_uninit = ole_hr >= 0;

        let data_obj = CfHdropDataObject::new_raw(path);
        let drop_source = Box::into_raw(Box::new(DropSource {
            vtbl: &DROP_SOURCE_VTBL,
            refs: AtomicU32::new(1),
        })) as *mut c_void;

        ReleaseCapture();
        let mut effect = 0u32;
        let _drag_hr = DoDragDrop(
            data_obj,
            drop_source,
            DROPEFFECT_COPY | DROPEFFECT_LINK,
            &mut effect,
        );

        do_release(data_obj);
        ds_release(drop_source);

        if should_uninit {
            OleUninitialize();
        }

        // Ensure baseview / egui doesn't stay stuck thinking LMB is held after OLE drag loop
        if !hwnd.is_null() {
            PostMessageW(hwnd, WM_LBUTTONUP, 0, 0);
        }
    }

    unsafe extern "system" fn drag_timer_proc(
        _hwnd: *mut c_void,
        _msg: u32,
        id_event: usize,
        _time: u32,
    ) {
        KillTimer(ptr::null_mut(), id_event);

        let _ = std::panic::catch_unwind(|| {
            if DRAG_IN_PROGRESS.swap(true, Ordering::AcqRel) {
                return;
            }
            let _guard = DragGuard;

            let pending = PENDING_DRAG.lock().ok().and_then(|mut g| g.take());
            let Some(pending) = pending else {
                return;
            };

            // Abort gracefully if user already released the left mouse button before timer fired
            if (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) == 0 {
                return;
            }

            run_ole_file_drag(&pending.path, pending.hwnd as *mut c_void);
        });
    }

    /// Schedule a pure in-memory `CF_HDROP` OLE drag-and-drop on a 1 ms Win32 thread timer so
    /// `draw_ui()`, `egui_ctx.end_pass()`, and `baseview`'s `WndProc` fully unwind before
    /// `DoDragDrop` starts its modal loop.
    pub fn start_wav_file_drag(path: &Path) -> Result<(), String> {
        if DRAG_IN_PROGRESS.load(Ordering::Acquire) {
            return Ok(());
        }
        if !path.exists() {
            return Err("WAV file not found".to_string());
        }

        unsafe {
            let mut hwnd = GetCapture();
            if hwnd.is_null() {
                hwnd = GetFocus();
            }

            if let Ok(mut slot) = PENDING_DRAG.lock() {
                *slot = Some(PendingDrag {
                    path: path.to_path_buf(),
                    hwnd: hwnd as usize,
                });
            } else {
                return Err("Drag queue locked".to_string());
            }

            let timer_id = SetTimer(ptr::null_mut(), 0, 1, Some(drag_timer_proc));
            if timer_id == 0 {
                if let Ok(mut slot) = PENDING_DRAG.lock() {
                    *slot = None;
                }
                return Err("SetTimer failed".to_string());
            }
        }
        Ok(())
    }

    pub fn open_folder(dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::process::Command::new("explorer")
            .arg(clean_win_path(dir))
            .spawn();
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;

        #[link(name = "shell32")]
        extern "system" {
            fn DragQueryFileW(hdrop: *mut c_void, i_file: u32, lpsz_file: *mut u16, cch: u32) -> u32;
        }

        #[test]
        fn cf_hdrop_data_object_and_drop_source_com_lifecycle_is_safe() {
            assert_eq!(std::mem::size_of::<FormatEtc>(), 32);
            assert_eq!(std::mem::size_of::<StgMedium>(), 24);
            assert_eq!(std::mem::size_of::<DropFiles>(), 20);

            let tmp = std::env::temp_dir().join("ofv_grain_cf_hdrop_test.wav");
            std::fs::write(&tmp, b"RIFF").expect("create temp wav");
            let expected = clean_win_path(&tmp);

            unsafe {
                let data_obj = CfHdropDataObject::new_raw(&tmp);
                let fmt = hdrop_format();

                assert_eq!(do_query_get_data(data_obj, &fmt), S_OK);

                // Verify EnumFormatEtc lifecycle (Next, Reset, Clone, Release)
                let mut enum_ptr: *mut c_void = ptr::null_mut();
                assert_eq!(do_enum_format_etc(data_obj, DATADIR_GET, &mut enum_ptr), S_OK);
                assert!(!enum_ptr.is_null());

                let mut out_fmt = FormatEtc {
                    cf_format: 0,
                    ptd: ptr::null_mut(),
                    dw_aspect: 0,
                    lindex: 0,
                    tymed: 0,
                };
                let mut fetched = 0u32;
                assert_eq!(ef_next(enum_ptr, 1, &mut out_fmt, &mut fetched), S_OK);
                assert_eq!(fetched, 1);
                assert_eq!(out_fmt.cf_format, CF_HDROP);
                assert_eq!(ef_next(enum_ptr, 1, &mut out_fmt, &mut fetched), S_FALSE);
                assert_eq!(fetched, 0);
                assert_eq!(ef_reset(enum_ptr), S_OK);

                let mut cloned: *mut c_void = ptr::null_mut();
                assert_eq!(ef_clone(enum_ptr, &mut cloned), S_OK);
                assert!(!cloned.is_null());
                assert_eq!(ef_next(cloned, 1, &mut out_fmt, &mut fetched), S_OK);
                assert_eq!(fetched, 1);
                assert_eq!(ef_release(cloned), 0);
                assert_eq!(ef_release(enum_ptr), 0);

                // Verify GetData builds a real Windows HDROP readable by shell32!DragQueryFileW
                let mut medium = StgMedium {
                    tymed: 0,
                    data: ptr::null_mut(),
                    p_unk_for_release: ptr::null_mut(),
                };
                assert_eq!(do_get_data(data_obj, &fmt, &mut medium), S_OK);
                assert_eq!(medium.tymed, TYMED_HGLOBAL);
                assert!(!medium.data.is_null());

                let count = DragQueryFileW(medium.data, u32::MAX, ptr::null_mut(), 0);
                assert_eq!(count, 1);
                let len = DragQueryFileW(medium.data, 0, ptr::null_mut(), 0);
                let mut buf = vec![0u16; len as usize + 1];
                let copied = DragQueryFileW(medium.data, 0, buf.as_mut_ptr(), buf.len() as u32);
                assert_eq!(copied, len);
                let decoded = OsString::from_wide(&buf[..copied as usize])
                    .to_string_lossy()
                    .to_string();
                assert_eq!(decoded, expected);

                GlobalFree(medium.data);
                assert_eq!(do_release(data_obj), 0);

                // Verify DropSource lifecycle & fail-safe QueryContinueDrag
                let drop_source = Box::into_raw(Box::new(DropSource {
                    vtbl: &DROP_SOURCE_VTBL,
                    refs: AtomicU32::new(1),
                })) as *mut c_void;
                let mut queried: *mut c_void = ptr::null_mut();
                assert_eq!(ds_query_interface(drop_source, &IID_IDROPSOURCE, &mut queried), S_OK);
                assert_eq!(queried, drop_source);
                assert_eq!(ds_query_continue_drag(drop_source, 1, MK_LBUTTON), DRAGDROP_S_CANCEL);
                assert_eq!(ds_query_continue_drag(drop_source, 0, MK_RBUTTON), DRAGDROP_S_CANCEL);
                assert_eq!(ds_query_continue_drag(drop_source, 0, 0), DRAGDROP_S_DROP);
                assert_eq!(ds_add_ref(drop_source), 3);
                assert_eq!(ds_release(drop_source), 2);
                assert_eq!(ds_release(drop_source), 1);
                assert_eq!(ds_release(drop_source), 0);
            }

            let _ = std::fs::remove_file(&tmp);
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::path::Path;

    pub fn is_drag_in_progress() -> bool {
        false
    }

    pub fn start_wav_file_drag(path: &Path) -> Result<(), String> {
        if !path.exists() {
            return Err("WAV file not found".to_string());
        }
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Could not reveal WAV in Finder: {e}"))?;
        Ok(())
    }

    pub fn open_folder(dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::process::Command::new("open").arg(dir).spawn();
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod imp {
    use std::path::Path;

    pub fn is_drag_in_progress() -> bool {
        false
    }

    pub fn start_wav_file_drag(_path: &Path) -> Result<(), String> {
        Err("Drag-and-drop supported on Windows and Finder reveal on macOS".to_string())
    }

    pub fn open_folder(_dir: &Path) {}
}

pub fn is_drag_in_progress() -> bool {
    imp::is_drag_in_progress()
}

pub fn start_wav_file_drag(path: &Path) -> Result<(), String> {
    imp::start_wav_file_drag(path)
}

pub fn open_folder(dir: &Path) {
    imp::open_folder(dir);
}
