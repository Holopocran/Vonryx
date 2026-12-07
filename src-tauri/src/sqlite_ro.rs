//! Leitor SQLite somente leitura usando a DLL nativa `winsqlite3.dll` do Windows 10/11.
//! Zero dependências extras, zero bloqueios de escrita em bancos de launchers (GOG Galaxy, Amazon, itch.io).

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::sync::OnceLock;

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
const SQLITE_OPEN_URI: c_int = 0x0000_0040;

type Sqlite3OpenV2 = unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type Sqlite3CloseV2 = unsafe extern "C" fn(*mut c_void) -> c_int;
type Sqlite3BusyTimeout = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type Sqlite3PrepareV2 = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int;
type Sqlite3Step = unsafe extern "C" fn(*mut c_void) -> c_int;
type Sqlite3Finalize = unsafe extern "C" fn(*mut c_void) -> c_int;
type Sqlite3ColumnCount = unsafe extern "C" fn(*mut c_void) -> c_int;
type Sqlite3ColumnText = unsafe extern "C" fn(*mut c_void, c_int) -> *const u8;
type Sqlite3ColumnBytes = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

struct SqliteApi {
    open_v2: Sqlite3OpenV2,
    close_v2: Sqlite3CloseV2,
    busy_timeout: Sqlite3BusyTimeout,
    prepare_v2: Sqlite3PrepareV2,
    step: Sqlite3Step,
    finalize: Sqlite3Finalize,
    column_count: Sqlite3ColumnCount,
    column_text: Sqlite3ColumnText,
    column_bytes: Sqlite3ColumnBytes,
}

unsafe impl Send for SqliteApi {}
unsafe impl Sync for SqliteApi {}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *mut c_void;
}

fn load_api() -> Option<&'static SqliteApi> {
    static API: OnceLock<Option<SqliteApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let name: Vec<u16> = "winsqlite3.dll\0".encode_utf16().collect();
        let h = LoadLibraryW(name.as_ptr());
        if h.is_null() {
            return None;
        }
        macro_rules! sym {
            ($s:literal, $t:ty) => {{
                let p = GetProcAddress(h, concat!($s, "\0").as_ptr() as *const c_char);
                if p.is_null() {
                    return None;
                }
                std::mem::transmute::<*mut c_void, $t>(p)
            }};
        }
        Some(SqliteApi {
            open_v2: sym!("sqlite3_open_v2", Sqlite3OpenV2),
            close_v2: sym!("sqlite3_close_v2", Sqlite3CloseV2),
            busy_timeout: sym!("sqlite3_busy_timeout", Sqlite3BusyTimeout),
            prepare_v2: sym!("sqlite3_prepare_v2", Sqlite3PrepareV2),
            step: sym!("sqlite3_step", Sqlite3Step),
            finalize: sym!("sqlite3_finalize", Sqlite3Finalize),
            column_count: sym!("sqlite3_column_count", Sqlite3ColumnCount),
            column_text: sym!("sqlite3_column_text", Sqlite3ColumnText),
            column_bytes: sym!("sqlite3_column_bytes", Sqlite3ColumnBytes),
        })
    })
    .as_ref()
}

pub struct ReadOnlyDb {
    api: &'static SqliteApi,
    handle: *mut c_void,
}

impl ReadOnlyDb {
    /// Abre um arquivo SQLite em modo somente leitura (compatível com WAL/SHM).
    pub fn open(path: &Path) -> Option<Self> {
        if !path.is_file() {
            return None;
        }
        let api = load_api()?;
        let normalized = path.to_string_lossy().replace('\\', "/");
        let uri = format!("file:{}?mode=ro", normalized.replace('#', "%23").replace('?', "%3F"));
        let c_uri = CString::new(uri).ok()?;
        let mut handle: *mut c_void = std::ptr::null_mut();
        let rc = unsafe {
            (api.open_v2)(
                c_uri.as_ptr(),
                &mut handle,
                SQLITE_OPEN_READONLY | SQLITE_OPEN_URI,
                std::ptr::null(),
            )
        };
        if rc != SQLITE_OK || handle.is_null() {
            if !handle.is_null() {
                unsafe { (api.close_v2)(handle) };
            }
            return None;
        }
        unsafe { (api.busy_timeout)(handle, 1200) };
        Some(Self { api, handle })
    }

    /// Executa um `SELECT` e devolve cada linha como `Vec<Option<String>>`.
    pub fn query_rows(&self, sql: &str) -> Vec<Vec<Option<String>>> {
        let mut out = Vec::new();
        let Ok(c_sql) = CString::new(sql) else {
            return out;
        };
        let mut stmt: *mut c_void = std::ptr::null_mut();
        let rc = unsafe {
            (self.api.prepare_v2)(
                self.handle,
                c_sql.as_ptr(),
                -1,
                &mut stmt,
                std::ptr::null_mut(),
            )
        };
        if rc != SQLITE_OK || stmt.is_null() {
            return out;
        }
        let cols = unsafe { (self.api.column_count)(stmt) }.max(0) as usize;
        loop {
            let step_rc = unsafe { (self.api.step)(stmt) };
            if step_rc != SQLITE_ROW {
                break;
            }
            let mut row = Vec::with_capacity(cols);
            for i in 0..cols {
                let ptr = unsafe { (self.api.column_text)(stmt, i as c_int) };
                if ptr.is_null() {
                    row.push(None);
                } else {
                    let len = unsafe { (self.api.column_bytes)(stmt, i as c_int) }.max(0) as usize;
                    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
                    let s = match std::str::from_utf8(slice) {
                        Ok(v) => v.to_string(),
                        Err(_) => unsafe { CStr::from_ptr(ptr as *const c_char) }
                            .to_string_lossy()
                            .into_owned(),
                    };
                    row.push(Some(s));
                }
            }
            out.push(row);
        }
        unsafe { (self.api.finalize)(stmt) };
        out
    }
}

impl Drop for ReadOnlyDb {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { (self.api.close_v2)(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}
