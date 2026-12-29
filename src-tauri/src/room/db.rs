use crate::error;
use serde_json::{Map, Value};
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr,
};

#[link(name = "sqlite3")]
unsafe extern "C" {
    fn sqlite3_open_v2(
        path: *const c_char,
        db: *mut *mut c_void,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_exec(
        db: *mut c_void,
        sql: *const c_char,
        callback: *mut c_void,
        arg: *mut c_void,
        msg: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        n: c_int,
        stmt: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
    fn sqlite3_bind_text(
        stmt: *mut c_void,
        index: c_int,
        text: *const c_char,
        n: c_int,
        drop: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_step(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_count(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_name(stmt: *mut c_void, index: c_int) -> *const c_char;
    fn sqlite3_column_type(stmt: *mut c_void, index: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: *mut c_void, index: c_int) -> i64;
    fn sqlite3_column_text(stmt: *mut c_void, index: c_int) -> *const c_char;
    fn sqlite3_changes(db: *mut c_void) -> c_int;
    fn sqlite3_last_insert_rowid(db: *mut c_void) -> i64;
}

pub type Result<T> = std::result::Result<T, String>;
pub struct Db(*mut c_void);
struct Statement(*mut c_void);

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { sqlite3_close(self.0) };
    }
}
impl Drop for Statement {
    fn drop(&mut self) {
        unsafe { sqlite3_finalize(self.0) };
    }
}
impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let path = CString::new(path.as_os_str().as_bytes()).map_err(error)?;
        let mut db = ptr::null_mut();
        // SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE
        let status = unsafe { sqlite3_open_v2(path.as_ptr(), &mut db, 6, ptr::null()) };
        let db = Self(db);
        db.check(status)?;
        db.check(unsafe { sqlite3_busy_timeout(db.0, 5000) })?;
        Ok(db)
    }

    fn check(&self, status: c_int) -> Result<()> {
        if status == 0 {
            return Ok(());
        }
        if self.0.is_null() {
            return Err(format!("SQLite error {status}"));
        }
        let message = unsafe { CStr::from_ptr(sqlite3_errmsg(self.0)) };
        Err(message.to_string_lossy().into_owned())
    }

    pub fn exec(&self, sql: &str) -> Result<()> {
        let sql = CString::new(sql).map_err(error)?;
        self.check(unsafe {
            sqlite3_exec(
                self.0,
                sql.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        })
    }

    pub fn transaction<T>(&self, run: impl FnOnce() -> Result<T>) -> Result<T> {
        self.exec("BEGIN IMMEDIATE")?;
        match run().and_then(|value| self.exec("COMMIT").map(|()| value)) {
            Ok(value) => Ok(value),
            Err(e) => {
                let _ = self.exec("ROLLBACK");
                Err(e)
            }
        }
    }

    pub fn savepoint<T>(&self, run: impl FnOnce() -> Result<T>) -> Result<T> {
        self.exec("SAVEPOINT follow_up")?;
        match run() {
            Ok(value) => {
                self.exec("RELEASE follow_up")?;
                Ok(value)
            }
            Err(e) => {
                self.exec("ROLLBACK TO follow_up")?;
                self.exec("RELEASE follow_up")?;
                Err(e)
            }
        }
    }

    pub fn query(&self, sql: &str, params: &[&str]) -> Result<Vec<Value>> {
        let sql = CString::new(sql).map_err(error)?;
        // Keep bindings alive until the statement has been finalized.
        let params = params
            .iter()
            .map(|v| CString::new(*v))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(error)?;
        let mut statement = ptr::null_mut();
        self.check(unsafe {
            sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut statement, ptr::null_mut())
        })?;
        let statement = Statement(statement);
        for (index, param) in params.iter().enumerate() {
            self.check(unsafe {
                sqlite3_bind_text(statement.0, (index + 1) as c_int, param.as_ptr(), -1, None)
            })?;
        }
        let mut rows = Vec::new();
        loop {
            match unsafe { sqlite3_step(statement.0) } {
                101 => return Ok(rows), // SQLITE_DONE
                100 => {
                    // SQLITE_ROW
                    let len = unsafe { sqlite3_column_count(statement.0) };
                    let mut row = Map::new();
                    for i in 0..len {
                        // Non-NULL UTF-8 names and text survive until the next step.
                        let (name, value) = unsafe {
                            let name = CStr::from_ptr(sqlite3_column_name(statement.0, i))
                                .to_string_lossy()
                                .into_owned();
                            let value = match sqlite3_column_type(statement.0, i) {
                                1 => Value::from(sqlite3_column_int64(statement.0, i)),
                                3 => {
                                    let text = sqlite3_column_text(statement.0, i);
                                    if text.is_null() {
                                        Value::Null
                                    } else {
                                        Value::from(
                                            CStr::from_ptr(text).to_string_lossy().into_owned(),
                                        )
                                    }
                                }
                                _ => Value::Null,
                            };
                            (name, value)
                        };
                        row.insert(name, value);
                    }
                    rows.push(Value::Object(row));
                }
                status => self.check(status)?,
            }
        }
    }

    pub fn one(&self, sql: &str, params: &[&str]) -> Result<Value> {
        self.query(sql, params)?
            .into_iter()
            .next()
            .ok_or_else(|| "Record not found".into())
    }

    pub fn change(&self, sql: &str, params: &[&str]) -> Result<usize> {
        self.query(sql, params)?;
        Ok(unsafe { sqlite3_changes(self.0) } as usize)
    }

    pub fn inserted_id(&self) -> i64 {
        unsafe { sqlite3_last_insert_rowid(self.0) }
    }
}
