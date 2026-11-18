//! The Windows command sandbox: a fresh AppContainer per command.
//!
//! Boundary ([AppContainer isolation](https://learn.microsoft.com/en-us/windows/win32/secauthz/appcontainer-isolation)):
//! the child token carries an AppContainer SID that no user object names and no capability. The
//! profile lists the documented minimal volume-root metadata capability, but Windows refuses it in
//! a process token, so the process does not hold it; shells initialise without it. A user may
//! allow network for one exact command, which adds only `internetClient` to that one process token.
//! Reach is decided by the DACL of each object, so every object the command may use is granted
//! here, one at a time, and nothing else is.
//!
//! # Why one object at a time, with a DACL write that cannot walk, through a handle with no
//! share-checked right
//!
//! Two properties make a bounded grant possible.
//!
//! **One object, never a tree.** Every DACL write goes through
//! [`SetKernelObjectSecurity`](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-setkernelobjectsecurity)
//! on the handle this module opened: it replaces that one object's security descriptor and never
//! propagates an inheritable ACE to existing children (both `SetSecurityInfo` under the access mask
//! the sharing fix needs, and an `OpenFileById` handle, were measured to stamp existing children).
//! It keeps the object's DACL state: `SE_DACL_PROTECTED` and, for an auto-inherited DACL,
//! `SE_DACL_AUTO_INHERITED` with the `SE_DACL_AUTO_INHERIT_REQ` request bit — measured on NTFS,
//! `AI` alone came back without the flag while `AR`+`AI` kept it, and neither walks a tree. The tree
//! is therefore enumerated here: each object is opened without resolving a reparse point, its final
//! path is checked against the granted root, and only then is its own ACE written. Windows still
//! applies the (inheritable) directory ACE to objects created later, which is why directories get
//! one and files do not. The regression tests that an existing child is not stamped and that a
//! protected/auto-inherited DACL is unchanged pin this.
//!
//! **No sharing conflict.** The handle asks only for rights the share-mode check does not inspect
//! (sharing tests read data, write data, append, execute and delete). A directory another process
//! holds as its working directory — a terminal shell, a running background process, an editor — or a
//! file another program keeps open made an earlier `MAXIMUM_ALLOWED` handle fail with
//! `os error 32`, and cleanup failed the same way. `ACE_HANDLE_ACCESS` asks for
//! `READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE`, and
//! `DESCRIBE_ACCESS` (a handle that is only read) for
//! `READ_CONTROL | FILE_READ_ATTRIBUTES | SYNCHRONIZE`; neither can be blocked by another
//! process's share mode. `FILE_WRITE_ATTRIBUTES` is there for the change-time suppression the
//! checkpoints rely on, and is equally outside the sharing check.
//!
//! A reparse point is skipped, never followed, so a junction in a project (`node_modules`, for
//! example) neither fails the command nor exposes its target. A file with more than one hardlink is
//! skipped as well: the same inode can be named outside the granted roots, and writing its ACL
//! would change that other name's access.
//!
//! Paths in errors are printed in their shell-compatible form
//! ([`crate::native::sandbox::plain_canonical`]), never with the `\\?\` prefix.
//!
//! # What is recorded and removed
//!
//! Every successfully written grant is recorded immediately as the object's identity (volume
//! serial and file index), so a failure or cancellation half way leaves nothing untracked: the
//! failing grant rolls every recorded entry back, and nothing stays behind for the next command
//! to trip over. No file handle is retained: an open handle postpones `DeleteFile` on NTFS, and a
//! build deletes and recreates files all the time.
//!
//! Cleanup re-opens each record through `OpenFileById`, refuses a record whose object is gone (a
//! deleted file cannot be cleaned, and the path it used to have is not touched), and removes only
//! this sandbox's SID from the object's *current* DACL, so an unrelated ACL change — including
//! one made concurrently by another sandbox — survives. A second, bounded sweep starts from each
//! granted root's current location and removes the inherited SID from everything the command
//! created. That sweep processes links and hardlinked files too (the command may have created
//! them), but it never descends into a reparse point's target. The job is killed and reaped by
//! the caller before cleanup runs.
//!
//! In-process ACL read/modify/write is serialized between sandboxes, so two commands granting the
//! same object cannot lose each other's entry.
//!
//! A crash of this process can still leave the ACEs and the profile of that one command behind.
//! They grant a SID that no later command reuses, and this module makes no recovery claim beyond
//! that.
//!
//! The child is created with `EXTENDED_STARTUPINFO_PRESENT`, the security-capabilities and
//! inherited-handle-list attributes, `CREATE_UNICODE_ENVIRONMENT` and `CREATE_SUSPENDED`, put into a
//! kill-on-close job object and only then resumed. The three handles the child inherits are named
//! explicitly, so no other inheritable handle of the app is passed on.

use super::env::Env;
use super::process_tree::KillHandle;
use std::ffi::{c_void, OsStr};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    LocalFree, SetHandleInformation, ERROR_ALREADY_EXISTS, ERROR_INVALID_PARAMETER, ERROR_SUCCESS,
    HANDLE, HANDLE_FLAG_INHERIT, HLOCAL, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    GetSecurityInfo, SetEntriesInAclW, EXPLICIT_ACCESS_W, NO_MULTIPLE_TRUSTEE, SET_ACCESS,
    SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile,
};
use windows_sys::Win32::Security::{
    AclSizeInformation, AddAce, DeriveCapabilitySidsFromName, EqualSid, FreeSid, GetAce,
    GetAclInformation, GetSecurityDescriptorControl, InitializeAcl, InitializeSecurityDescriptor,
    SetKernelObjectSecurity, SetSecurityDescriptorControl, SetSecurityDescriptorDacl, ACE_HEADER,
    ACL, ACL_SIZE_INFORMATION, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION,
    OBJECT_INHERIT_ACE, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES,
    SECURITY_DESCRIPTOR, SECURITY_DESCRIPTOR_CONTROL, SE_DACL_AUTO_INHERITED,
    SE_DACL_AUTO_INHERIT_REQ, SE_DACL_PROTECTED, SID_AND_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FileAttributeTagInfo, FileBasicInfo, FileIdType, FileStandardInfo,
    GetFileInformationByHandle, GetFileInformationByHandleEx, GetFinalPathNameByHandleW,
    OpenFileById, SetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_BASIC_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_EXECUTE,
    FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0,
    FILE_NAME_NORMALIZED, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_STANDARD_INFO, FILE_WRITE_ATTRIBUTES, OPEN_EXISTING, VOLUME_NAME_DOS,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, ResumeThread, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
};

use super::win_job::Job;

/// Read, write, execute and delete on a granted root.
const READ_WRITE: u32 = FILE_GENERIC_READ | FILE_GENERIC_WRITE | FILE_GENERIC_EXECUTE | DELETE;
/// `DELETE` (0x0001_0000) from the `ACCESS_MASK` type; windows-sys keeps it in another feature.
const DELETE: u32 = 0x0001_0000;
/// Read and execute only: a toolchain directory.
const READ_EXECUTE: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
/// The rights a handle whose DACL is written asks for: read the DACL, write it, read the metadata
/// [`describe`] needs, suppress the change-time update, and wait. None of them takes part in the
/// share-mode check (only read data, write data, append, execute and delete are checked), so an
/// object another process is using — a shell's working directory, a file held open without
/// share-delete — can still be opened and granted.
const ACE_HANDLE_ACCESS: u32 =
    READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE;
/// The rights of a handle that is only described or used as an `OpenFileById` volume hint.
const DESCRIBE_ACCESS: u32 = READ_CONTROL | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
/// `READ_CONTROL` (0x0002_0000), `WRITE_DAC` (0x0004_0000) and `SYNCHRONIZE` (0x0010_0000) of the
/// `ACCESS_MASK` type. windows-sys keeps them in feature sets this crate does not enable, like
/// [`DELETE`].
const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const SYNCHRONIZE: u32 = 0x0010_0000;
/// `MAXDWORD`, the "append at the end" index of `AddAce`.
const MAXDWORD: u32 = u32::MAX;
/// `SECURITY_DESCRIPTOR_REVISION` of the security-descriptor API; windows-sys keeps it in a feature
/// this crate does not enable.
const SECURITY_DESCRIPTOR_REVISION: u32 = 1;

/// The capability every profile lists: the documented minimal volume-root metadata capability.
///
/// Its documented SID names the non-inheritable `S,RD,X` ACE on a volume root. It grants no file
/// content, write or delete access, and no process holds it: `CreateProcessW` refuses it in
/// `SECURITY_CAPABILITIES` with ERROR_INVALID_PARAMETER (measured on Windows 11, with and without
/// `internetClient`), so a launch never names it. `isolatedWin32-profilesRootMinimal` and
/// `isolatedWin32-userProfileMinimal` were measured too but did not make plain-path PowerShell
/// delete/rename work under the user profile, so they are deliberately not added.
const VOLUME_ROOT_CAPABILITY: &str = "isolatedWin32-volumeRootMinimal";
/// The only network capability an approval can add, for that one command's container.
const INTERNET_CAPABILITY: &str = "internetClient";
/// `SE_GROUP_ENABLED` from `SID_AND_ATTRIBUTES`.
const SE_GROUP_ENABLED: u32 = 0x0000_0004;

/// How many objects one grant or one cleanup may touch before it fails closed.
const MAX_ENTRIES: usize = 150_000;
/// How long one grant or one cleanup may take before it fails closed.
const MAX_PREPARE: Duration = Duration::from_secs(120);

/// Serializes every in-process DACL read/modify/write, so two sandboxes granting or cleaning the
/// same object cannot overwrite each other's entry with a stale copy of the list.
static ACL_WRITE: Mutex<()> = Mutex::new(());

fn lock_acl() -> std::sync::MutexGuard<'static, ()> {
    // A panic while holding the lock must not stop the remaining cleanup: the list is read again
    // inside the lock, so a poisoned guard carries no torn state.
    ACL_WRITE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

fn os_error(what: &str, code: u32) -> io::Error {
    io::Error::other(format!(
        "{what} failed (0x{code:08X}: {})",
        io::Error::from_raw_os_error(code as i32)
    ))
}

/// A Win32 BOOL-returning call, with a named error that carries the real OS code.
fn win_call(what: &str, ok: i32) -> io::Result<()> {
    if ok == 0 {
        let code = io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
        return Err(os_error(what, code));
    }
    Ok(())
}

/// One documented AppContainer capability, derived by name.
///
/// `DeriveCapabilitySidsFromName` allocates every SID and both arrays; the caller frees each SID
/// and then each array with `LocalFree` (Microsoft's documented ownership), which Drop does.
struct Capability {
    group_sids: *mut PSID,
    group_count: u32,
    sids: *mut PSID,
    sid_count: u32,
    attributes: SID_AND_ATTRIBUTES,
}

impl Capability {
    fn derive(name: &str) -> io::Result<Capability> {
        let name_w = wide(OsStr::new(name));
        let mut group_sids: *mut PSID = std::ptr::null_mut();
        let mut group_count = 0u32;
        let mut sids: *mut PSID = std::ptr::null_mut();
        let mut sid_count = 0u32;
        // SAFETY: a NUL-terminated name and out pointers; the API allocates the arrays.
        let ok = unsafe {
            DeriveCapabilitySidsFromName(
                name_w.as_ptr(),
                &mut group_sids,
                &mut group_count,
                &mut sids,
                &mut sid_count,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut capability = Capability {
            group_sids,
            group_count,
            sids,
            sid_count,
            attributes: SID_AND_ATTRIBUTES {
                Sid: std::ptr::null_mut(),
                Attributes: SE_GROUP_ENABLED,
            },
        };
        if sid_count != 1 || sids.is_null() {
            return Err(io::Error::other(format!(
                "DeriveCapabilitySidsFromName({name}) did not return exactly one SID"
            )));
        }
        // SAFETY: `sid_count` is one and the array was allocated by the API above.
        capability.attributes.Sid = unsafe { *sids };
        Ok(capability)
    }

    fn attributes(&self) -> SID_AND_ATTRIBUTES {
        SID_AND_ATTRIBUTES {
            Sid: self.attributes.Sid,
            Attributes: self.attributes.Attributes,
        }
    }
}

impl Drop for Capability {
    fn drop(&mut self) {
        // SAFETY: arrays and SIDs allocated by DeriveCapabilitySidsFromName, freed exactly once in
        // the documented order.
        unsafe {
            if !self.sids.is_null() {
                for index in 0..self.sid_count as usize {
                    LocalFree(*self.sids.add(index) as HLOCAL);
                }
                LocalFree(self.sids as HLOCAL);
            }
            if !self.group_sids.is_null() {
                for index in 0..self.group_count as usize {
                    LocalFree(*self.group_sids.add(index) as HLOCAL);
                }
                LocalFree(self.group_sids as HLOCAL);
            }
        }
    }
}

/// A fresh AppContainer identity. Dropping it removes the profile.
pub struct Profile {
    name: String,
    sid: PSID,
    /// `internetClient` when the approval allowed the network. A process token holds only what
    /// `SECURITY_CAPABILITIES` names at `CreateProcessW`, never what the profile lists, so the
    /// launch passes it; the profile owns the SID for every launch.
    internet: Option<Capability>,
}

// SAFETY: `sid` and the capability SIDs are buffers owned by this value and only read by the
// access-check and process-creation APIs.
unsafe impl Send for Profile {}

impl Profile {
    /// A profile without network.
    pub fn create() -> io::Result<Profile> {
        Profile::create_with_network(false)
    }

    /// Create a profile with a name of its own; an existing name is never reused.
    ///
    /// `network` adds only the documented `internetClient` capability, and only for this container.
    /// No `privateNetworkClientServer`, no loopback exemption and no other capability is ever added.
    pub fn create_with_network(network: bool) -> io::Result<Profile> {
        // The profile lists the documented minimal volume-root capability. Windows refuses it in a
        // process token (`CreateProcessW` fails with ERROR_INVALID_PARAMETER, measured), so a
        // launch never names it and the process does not hold it.
        let volume = Capability::derive(VOLUME_ROOT_CAPABILITY)?;
        let internet = if network {
            Some(Capability::derive(INTERNET_CAPABILITY)?)
        } else {
            None
        };
        let mut capability_entries = vec![volume.attributes()];
        if let Some(internet) = &internet {
            capability_entries.push(internet.attributes());
        }
        for _ in 0..4 {
            let name = format!("ai-bridge.sandbox.{}", uuid::Uuid::new_v4().simple());
            let name_w = wide(OsStr::new(&name));
            let display_w = wide(OsStr::new("AI Bridge command sandbox"));
            let description_w = wide(OsStr::new(
                "Per-command AppContainer for AI Bridge native run_command",
            ));
            let mut sid: PSID = std::ptr::null_mut();
            // SAFETY: NUL-terminated buffers outlive the call; the capability array is a valid
            // SID_AND_ATTRIBUTES list and outlives the call.
            let hr = unsafe {
                CreateAppContainerProfile(
                    name_w.as_ptr(),
                    display_w.as_ptr(),
                    description_w.as_ptr(),
                    capability_entries.as_mut_ptr(),
                    capability_entries.len() as u32,
                    &mut sid,
                )
            };
            if hr >= 0 && !sid.is_null() {
                return Ok(Profile {
                    name,
                    sid,
                    internet,
                });
            }
            let code = hr as u32;
            if code == (0x8007_0000 | ERROR_ALREADY_EXISTS) {
                continue;
            }
            return Err(os_error("CreateAppContainerProfile", code));
        }
        Err(io::Error::other(
            "could not obtain a fresh AppContainer profile name",
        ))
    }

    pub fn sid(&self) -> PSID {
        self.sid
    }

    /// Remove the profile; the SID is freed exactly once.
    pub fn delete(&mut self) -> io::Result<()> {
        if self.sid.is_null() {
            return Ok(());
        }
        let name_w = wide(OsStr::new(&self.name));
        // SAFETY: the profile was created by this value.
        let hr = unsafe { DeleteAppContainerProfile(name_w.as_ptr()) };
        // SAFETY: freed once; the field is cleared so a second call cannot free it twice.
        unsafe { FreeSid(self.sid) };
        self.sid = std::ptr::null_mut();
        if hr < 0 {
            return Err(os_error("DeleteAppContainerProfile", hr as u32));
        }
        Ok(())
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = self.delete();
    }
}

/// One object opened for an ACL write or a cleanup.
struct Opened {
    path: PathBuf,
    handle: OwnedHandle,
    directory: bool,
    reparse: bool,
    links: u32,
    volume: u32,
    index: u64,
    /// The exact normalized final path the file system reports. It is never lowercased: a
    /// case-sensitive directory can hold two siblings that differ only in case, so the
    /// "still under the granted root" check compares the real case and refuses on a difference.
    final_path: String,
}

/// Describe an open handle: attributes, identity and the path it names right now.
fn describe(path: &Path, handle: OwnedHandle) -> io::Result<Opened> {
    let raw = handle.as_raw_handle() as HANDLE;
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid handle and a correctly sized out struct.
    if unsafe { GetFileInformationByHandle(raw, &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut tag: FILE_ATTRIBUTE_TAG_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: as above; the tag struct is what the class returns.
    if unsafe {
        GetFileInformationByHandleEx(
            raw,
            FileAttributeTagInfo,
            &mut tag as *mut _ as *mut c_void,
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: a valid handle and a buffer of the given length.
        let written = unsafe {
            GetFinalPathNameByHandleW(
                raw,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        };
        if written == 0 {
            return Err(io::Error::last_os_error());
        }
        if (written as usize) < buffer.len() {
            buffer.truncate(written as usize);
            break;
        }
        buffer.resize(written as usize + 1, 0);
    }
    let exact = String::from_utf16_lossy(&buffer);
    Ok(Opened {
        path: path.to_owned(),
        handle,
        directory: tag.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0,
        reparse: tag.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0,
        links: info.nNumberOfLinks,
        volume: info.dwVolumeSerialNumber,
        index: ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
        final_path: exact,
    })
}

/// Open one object by path without resolving a reparse point.
///
/// The access mask is chosen by the caller: [`ACE_HANDLE_ACCESS`] for a handle whose DACL is
/// written, [`DESCRIBE_ACCESS`] for one that is only read. Neither contains a right the share-mode
/// check tests, so a directory another process holds open cannot fail the grant.
fn open_with(path: &Path, access: u32) -> io::Result<Opened> {
    let path_w = wide(path.as_os_str());
    // SAFETY: the path buffer outlives the call; the handle is owned by the result.
    let handle = unsafe {
        CreateFileW(
            path_w.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE || handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle is ours for the lifetime of `Opened`.
    let handle = unsafe { OwnedHandle::from_raw_handle(handle as _) };
    describe(path, handle)
}

/// A path as an error message prints it: the shell-compatible spelling, never the `\\?\` form.
fn shown(path: &Path) -> PathBuf {
    crate::native::sandbox::plain_canonical(path.to_path_buf())
}

/// Open one object whose DACL is about to be written (or revoked).
fn open_object(path: &Path) -> io::Result<Opened> {
    open_with(path, ACE_HANDLE_ACCESS)
}

/// Whether the object behind an identity handle still has a live name.
///
/// `DeletePending` or zero links means the object has no reachable name any more (a pending-delete
/// file can be surfaced under a synthetic store path). The name itself is never used as a signal:
/// a live workspace directory may legitimately be called `$Extend` or `$Deleted`.
fn is_pending_delete(handle: HANDLE) -> io::Result<bool> {
    let mut info: FILE_STANDARD_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: a valid handle and a correctly sized out struct for this information class.
    let queried = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileStandardInfo,
            &mut info as *mut _ as *mut c_void,
            std::mem::size_of::<FILE_STANDARD_INFO>() as u32,
        )
    };
    if queried == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info.DeletePending || info.NumberOfLinks == 0)
}

/// Keep ACL-only changes from moving the file's change time through this metadata handle.
///
/// `FILE_BASIC_INFO` with `ChangeTime = -1` asks the file system not to update that timestamp for
/// this handle's subsequent writes; zero in the other fields means "leave unchanged". The
/// suppression is handle-local, so an external writer's own handle still gets a normal change
/// time. A file system that refuses it fails the grant closed.
fn suppress_change_time(handle: HANDLE) -> io::Result<()> {
    let info = FILE_BASIC_INFO {
        CreationTime: 0,
        LastAccessTime: 0,
        LastWriteTime: 0,
        ChangeTime: -1,
        FileAttributes: 0,
    };
    // SAFETY: a valid handle and a correctly sized FILE_BASIC_INFO that outlives the call.
    let set = unsafe {
        SetFileInformationByHandle(
            handle,
            FileBasicInfo,
            &info as *const FILE_BASIC_INFO as *const c_void,
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        )
    };
    if set == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Write `acl` as the DACL of exactly this one object.
///
/// `SetKernelObjectSecurity` replaces one object's security descriptor and never propagates an
/// inheritable ACE to existing children, so the grant stays bounded to the objects this module
/// opened. (The handle-based `SetSecurityInfo` did stamp existing children under the explicit mask
/// the sharing fix needs, so it is no longer used for the write.)
///
/// `source` is the descriptor [`GetSecurityInfo`] returned for the same object; its DACL state bits
/// are carried over so the object keeps the state its parent gave it: `SE_DACL_PROTECTED` as it was,
/// and for an auto-inherited DACL both `SE_DACL_AUTO_INHERITED` and `SE_DACL_AUTO_INHERIT_REQ` —
/// measured on NTFS, `AI` alone is dropped on this call (`D:AI` came back `D:`), while `AR`+`AI`
/// keeps it (`D:AI` stays `D:AI`) and still walks no tree. A DACL that was never auto-inherited gets
/// neither bit.
///
/// # Safety
///
/// `handle` must be a valid handle to a kernel object whose DACL may be written (the caller opens
/// it with `WRITE_DAC`). `acl` must be a valid ACL that outlives this call, and `source` a valid
/// security descriptor the caller still owns (it is only read).
fn write_dacl(handle: HANDLE, acl: *mut ACL, source: PSECURITY_DESCRIPTOR) -> io::Result<()> {
    let mut control: SECURITY_DESCRIPTOR_CONTROL = 0;
    let mut revision: u32 = 0;
    // SAFETY: `source` is a valid descriptor owned by the caller for this call.
    win_call("GetSecurityDescriptorControl", unsafe {
        GetSecurityDescriptorControl(source, &mut control, &mut revision)
    })?;
    // An absolute descriptor: it refers to `acl` instead of copying it, and lives on this stack
    // frame for the duration of the write.
    let mut descriptor: SECURITY_DESCRIPTOR = unsafe { std::mem::zeroed() };
    let descriptor_ptr = &mut descriptor as *mut SECURITY_DESCRIPTOR as PSECURITY_DESCRIPTOR;
    // SAFETY: `descriptor` is a correctly sized, zeroed SECURITY_DESCRIPTOR.
    win_call("InitializeSecurityDescriptor", unsafe {
        InitializeSecurityDescriptor(descriptor_ptr, SECURITY_DESCRIPTOR_REVISION)
    })?;
    // SAFETY: `acl` was built by SetEntriesInAclW and outlives this call; the DACL is present and
    // not defaulted.
    win_call("SetSecurityDescriptorDacl", unsafe {
        SetSecurityDescriptorDacl(descriptor_ptr, 1, acl, 0)
    })?;
    // Carry the DACL's own state. `AR` is a request only in the sense that the flag is kept; on this
    // call the kernel does not walk the tree (the measurement above is the proof).
    let mut carry = control & SE_DACL_PROTECTED;
    if control & SE_DACL_AUTO_INHERITED != 0 {
        carry |= SE_DACL_AUTO_INHERITED | SE_DACL_AUTO_INHERIT_REQ;
    }
    if carry != 0 {
        // SAFETY: the three DACL state bits are of interest and only the carried ones are set.
        win_call("SetSecurityDescriptorControl", unsafe {
            SetSecurityDescriptorControl(
                descriptor_ptr,
                SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED | SE_DACL_AUTO_INHERIT_REQ,
                carry,
            )
        })?;
    }
    // SAFETY: a valid handle and a valid absolute descriptor that outlives the call.
    win_call("SetKernelObjectSecurity", unsafe {
        SetKernelObjectSecurity(handle, DACL_SECURITY_INFORMATION, descriptor_ptr)
    })
}

/// Write the ACE for `sid` into the DACL of the open object.
///
/// The DACL is rebuilt from the object's current one and written to that one object
/// ([`write_dacl`]); the handle asks only for rights outside the share-mode check, so the grant
/// succeeds even while another process uses the object. A null DACL (everyone, every access) is
/// refused instead of being narrowed to a DACL that only names this sandbox.
fn set_ace(handle: HANDLE, sid: PSID, mode: i32, mask: u32, inheritable: bool) -> io::Result<()> {
    let _guard = lock_acl();
    // Access-control changes must not move the file's change time: checkpoint continuity would see
    // a content change that never happened. This is scoped to this metadata handle.
    suppress_change_time(handle)?;
    let mut old_acl: *mut ACL = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: a valid handle and out pointers; the descriptor is freed below.
    let rc = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut old_acl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(os_error("GetSecurityInfo", rc));
    }
    let result = (|| {
        if old_acl.is_null() {
            // Converting a null DACL into one that names only this sandbox would take access away
            // from every other principal. Refuse instead of silently restricting the object.
            return Err(io::Error::other(
                "the object has no access control list (everyone has full access); the sandbox \
                 refuses to narrow it",
            ));
        }
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: mask,
            grfAccessMode: mode,
            grfInheritance: if inheritable {
                OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE
            } else {
                0
            },
            Trustee: TRUSTEE_W {
                pMultipleTrustee: std::ptr::null_mut(),
                MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_UNKNOWN,
                ptstrName: sid as *mut u16,
            },
        };
        let mut new_acl: *mut ACL = std::ptr::null_mut();
        // SAFETY: one well-formed entry and the current DACL are accepted; the result is
        // allocated by the API and freed below.
        let rc = unsafe { SetEntriesInAclW(1, &entry, old_acl, &mut new_acl) };
        if rc != ERROR_SUCCESS {
            return Err(os_error("SetEntriesInAcl", rc));
        }
        // One object only: `write_dacl` never propagates into children.
        let written = write_dacl(handle, new_acl, descriptor);
        // SAFETY: allocated by SetEntriesInAclW for this call.
        unsafe { LocalFree(new_acl as HLOCAL) };
        written?;
        Ok(())
    })();
    // SAFETY: returned by GetSecurityInfo.
    unsafe { LocalFree(descriptor as HLOCAL) };
    result
}

/// Walk every ACE of `acl` in order, shared by the presence check and the removal.
///
/// The visitor receives the ACE header and, for the two plain ACE types that carry a trustee SID
/// (`ACCESS_ALLOWED_ACE_TYPE`, `ACCESS_DENIED_ACE_TYPE`), that SID. Object and callback ACEs have a
/// different layout, so they arrive with `None` and are never compared or removed.
fn for_each_ace(
    acl: *mut ACL,
    mut visit: impl FnMut(*const ACE_HEADER, Option<PSID>) -> io::Result<()>,
) -> io::Result<()> {
    // SAFETY: `acl` is a valid ACL owned by the caller.
    let count = unsafe { (*acl).AceCount } as usize;
    for index in 0..count {
        let mut ace: *mut c_void = std::ptr::null_mut();
        // SAFETY: the index is inside the ACE count of this ACL.
        if unsafe { GetAce(acl, index as u32, &mut ace) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let header = ace as *const ACE_HEADER;
        // SAFETY: the header is the start of the ACE `GetAce` returned.
        let kind = unsafe { (*header).AceType } as u32;
        let sid = if kind == ACCESS_ALLOWED_ACE_TYPE || kind == ACCESS_DENIED_ACE_TYPE {
            // SAFETY: both plain types carry the SID directly after the header and access mask.
            Some(unsafe { (ace as *const u8).add(8) } as PSID)
        } else {
            None
        };
        visit(header, sid)?;
    }
    Ok(())
}

/// Remove every ACE for `sid` from the current DACL of the open object.
///
/// Only the trustee is named, so unrelated ACEs (including ones added concurrently) stay as they
/// are. The ACL is rebuilt here instead of with `SetEntriesInAclW(REVOKE_ACCESS)`: measured on
/// NTFS, that call left an inherited (`ID`) ACE in place and may reorder the list, while a DACL
/// built without the entry is honoured as written. Every other ACE is copied through `AddAce`
/// exactly as it was, in order and with its flags. Returns whether the DACL changed.
fn revoke_sid(handle: HANDLE, sid: PSID) -> io::Result<bool> {
    let _guard = lock_acl();
    let mut old_acl: *mut ACL = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: a valid handle and out pointers; the descriptor is freed below.
    let rc = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut old_acl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(os_error("GetSecurityInfo", rc));
    }
    let result = (|| {
        if old_acl.is_null() {
            // A null DACL names nothing: nothing to remove, and no write (the change time stays).
            return Ok(false);
        }
        let mut size: ACL_SIZE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a valid ACL and a correctly sized out struct for this information class.
        win_call("GetAclInformation", unsafe {
            GetAclInformation(
                old_acl,
                &mut size as *mut ACL_SIZE_INFORMATION as *mut c_void,
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        })?;
        let bytes = (size.AclBytesInUse as usize).max(std::mem::size_of::<ACL>());
        // `u64` words keep the ACL block DWORD-aligned; the old size is enough because entries are
        // only removed.
        let mut buffer = vec![0_u64; bytes.div_ceil(8)];
        let new_acl = buffer.as_mut_ptr() as *mut ACL;
        let revision = u32::from(unsafe { (*old_acl).AclRevision });
        // SAFETY: the buffer holds at least `bytes`, and the ACL's own revision is reused.
        win_call("InitializeAcl", unsafe {
            InitializeAcl(new_acl, bytes as u32, revision)
        })?;
        let mut removed = 0_usize;
        for_each_ace(old_acl, |header, ace_sid| {
            if let Some(ace_sid) = ace_sid {
                // SAFETY: two SID pointers returned by the API.
                if unsafe { EqualSid(ace_sid, sid) } != 0 {
                    removed += 1;
                    return Ok(());
                }
            }
            // SAFETY: the ACE lies inside the old ACL, its header carries its exact length, and
            // `AddAce` copies `AceSize` bytes to the end of the new ACL.
            let length = u32::from(unsafe { (*header).AceSize });
            win_call("AddAce", unsafe {
                AddAce(new_acl, revision, MAXDWORD, header as *const c_void, length)
            })
        })?;
        if removed == 0 {
            return Ok(false);
        }
        suppress_change_time(handle)?;
        write_dacl(handle, new_acl, descriptor)?;
        Ok(true)
    })();
    // SAFETY: returned by GetSecurityInfo.
    unsafe { LocalFree(descriptor as HLOCAL) };
    result
}

/// The stable identity of one granted object, recorded immediately after its ACE is written.
///
/// No per-file handle is kept: an open handle postpones `DeleteFile` on NTFS, and a build deletes
/// and recreates files all the time. The identity is enough to find the same object again with
/// [`OpenFileById`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-openfilebyid).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Record {
    volume: u32,
    id: u64,
}

fn record_of(opened: &Opened) -> Record {
    Record {
        volume: opened.volume,
        id: opened.index,
    }
}

/// Whether a normalized final path is inside the granted root's `root\` prefix.
///
/// The comparison is case-exact on purpose: Windows can mark a directory case-sensitive, and then
/// `Foo` and `foo` are different siblings, so a lowercased prefix would accept an object outside
/// the granted tree.
fn path_is_under(final_path: &str, root_prefix: &str) -> bool {
    final_path.starts_with(root_prefix)
}

/// Re-open one recorded object by identity through a volume hint handle.
///
/// This handle only describes the object (name, identity, `DeletePending`); the DACL is written
/// through a `CreateFileW` handle with [`write_dacl`], which changes exactly that one object.
fn open_by_id(hint: HANDLE, record: Record, access: u32) -> io::Result<Opened> {
    let descriptor = FILE_ID_DESCRIPTOR {
        dwSize: std::mem::size_of::<FILE_ID_DESCRIPTOR>() as u32,
        Type: FileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 {
            FileId: record.id as i64,
        },
    };
    // SAFETY: a valid volume hint, a correctly sized descriptor and no template handle.
    let handle = unsafe {
        OpenFileById(
            hint,
            &descriptor,
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        )
    };
    if handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE || handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a fresh handle owned by the result.
    let handle = unsafe { OwnedHandle::from_raw_handle(handle as _) };
    let mut opened = describe(Path::new(""), handle)?;
    // The handle must be the recorded object before anything is changed through it.
    if record_of(&opened) != record {
        return Err(io::Error::other(
            "the object opened by id is not the recorded object",
        ));
    }
    // The walk enumerates the object by its current name.
    opened.path = PathBuf::from(&opened.final_path);
    Ok(opened)
}

/// Whether a recorded identity no longer names an object.
///
/// NTFS answers `OpenFileById` with `ERROR_FILE_NOT_FOUND` for a deleted record and, on this
/// build, with `ERROR_INVALID_PARAMETER` once the record number is reused or freed. Both mean the
/// object this sandbox changed is gone, so cleanup has nothing left to revoke; they are only read
/// that way for a recorded identity, never when checking a live root before granting.
fn id_is_gone(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
        || error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32)
}

/// The volume root of a DOS path (`\\?\C:\` or `\\?\UNC\server\share\`): any handle there is a
/// hint for `OpenFileById`, and taking it outside the granted roots keeps the hint from pinning a
/// workspace object against delete or rename.
fn volume_root(final_path: &str) -> Option<PathBuf> {
    let rest = final_path.strip_prefix(r"\\?\")?;
    if let Some(unc) = rest.strip_prefix("UNC\\") {
        let mut parts = unc.splitn(3, '\\');
        let server = parts.next().filter(|part| !part.is_empty())?;
        let share = parts.next().filter(|part| !part.is_empty())?;
        return Some(PathBuf::from(format!(r"\\?\UNC\{server}\{share}\")));
    }
    let bytes = rest.as_bytes();
    if bytes.len() >= 3 && bytes[1] == b':' && bytes[2] == b'\\' {
        return Some(PathBuf::from(format!(r"\\?\{}", &rest[..3])));
    }
    if let Some(end) = rest.find('\\') {
        return Some(PathBuf::from(format!(r"\\?\{}\", &rest[..end])));
    }
    None
}

/// The volume hint `OpenFileById` needs: any handle on the same volume, kept for the sandbox's
/// lifetime. The mask is [`DESCRIBE_ACCESS`], so it is exempt from the sharing check and never blocks
/// a rename, overwrite or delete of the object it was opened on.
fn volume_hint(path: &Path) -> io::Result<OwnedHandle> {
    Ok(open_with(path, DESCRIBE_ACCESS)?.handle)
}

/// What one enumeration touched.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WalkStats {
    pub granted: usize,
    pub skipped_reparse: usize,
    pub skipped_hardlinks: usize,
}

/// Which of the two walks is running.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WalkMode {
    /// Grant: skip links and pre-existing hardlinked files, so the walk never reaches an object
    /// that is also named outside the tree.
    Grant,
    /// Cleanup: visit every object (the command may have created a link or a hardlink and those
    /// inherited the SID) but still never descend into a reparse point's target.
    Cleanup,
}

/// Visit `root` and every descendant in pre-order, without following a reparse point.
///
/// Every object must still resolve under the granted root: an ancestor replaced by a junction is
/// refused instead of being granted. The walk is bounded by the shared entry budget and a deadline,
/// stops when the caller cancels, and holds one directory cursor per depth instead of collecting
/// the whole tree first. In `Grant` mode links and hardlinked files are skipped; in `Cleanup` mode
/// every object is visited (the command may have created them) but a reparse point's target is
/// still never enumerated.
fn walk(
    root: &Opened,
    mode: WalkMode,
    cancelled: &AtomicBool,
    budget: &mut usize,
    deadline: Instant,
    apply: &mut dyn FnMut(&Opened) -> io::Result<()>,
) -> Result<WalkStats, String> {
    let mut stats = WalkStats::default();
    if cancelled.load(Ordering::SeqCst) {
        return Err("the sandbox preparation was cancelled".into());
    }
    if Instant::now() >= deadline || *budget == 0 {
        return Err(budget_error());
    }
    *budget -= 1;
    let prefix = format!("{}\\", root.final_path);
    apply(root).map_err(|error| format!("{}: {error}", shown(&root.path).display()))?;
    stats.granted += 1;
    let mut stack: Vec<std::fs::ReadDir> = Vec::new();
    if root.directory && !root.reparse {
        stack.push(read_dir(&root.path)?);
    }
    while let Some(entries) = stack.last_mut() {
        if cancelled.load(Ordering::SeqCst) {
            return Err("the sandbox preparation was cancelled".into());
        }
        if Instant::now() >= deadline || *budget == 0 {
            return Err(budget_error());
        }
        let Some(entry) = entries.next() else {
            stack.pop();
            continue;
        };
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        #[cfg(test)]
        tests::before_open(&path);
        let opened =
            open_object(&path).map_err(|error| format!("{}: {error}", shown(&path).display()))?;
        if mode == WalkMode::Grant && opened.reparse {
            stats.skipped_reparse += 1;
            continue;
        }
        // A link is cleaned as the link itself, so its final path is not compared with the root;
        // for every other object the final path proves an ancestor did not become a junction.
        if !opened.reparse && !path_is_under(&opened.final_path, &prefix) {
            return Err(format!(
                "{}: resolves to {} instead of the granted root",
                shown(&path).display(),
                shown(Path::new(&opened.final_path)).display()
            ));
        }
        if mode == WalkMode::Grant && !opened.directory && opened.links > 1 {
            stats.skipped_hardlinks += 1;
            continue;
        }
        *budget -= 1;
        apply(&opened).map_err(|error| format!("{}: {error}", shown(&path).display()))?;
        stats.granted += 1;
        // A reparse point is a link: clean it, then stop. Its target is never enumerated.
        if opened.directory && !opened.reparse {
            stack.push(read_dir(&opened.path)?);
        }
    }
    Ok(stats)
}

fn budget_error() -> String {
    format!(
        "the sandbox cannot cover more than {MAX_ENTRIES} objects within {} seconds",
        MAX_PREPARE.as_secs()
    )
}

fn read_dir(directory: &Path) -> Result<std::fs::ReadDir, String> {
    std::fs::read_dir(directory).map_err(|error| format!("{}: {error}", shown(directory).display()))
}

/// Whether a path names a UNC share, in the plain or the canonical form.
fn is_unc(text: &str) -> bool {
    text.starts_with(r"\\?\UNC\") || (text.starts_with(r"\\") && !text.starts_with(r"\\?\"))
}

/// A path `CreateProcessW` and the shell can use as a working directory.
///
/// The app's roots are canonical and `std::fs::canonicalize` returns the `\\?\` form. A shell
/// started with that form as its working directory fails (`cmd.exe` reads it as a UNC path), so the
/// prefix is removed here — `\\?\UNC\server\share\x` becomes `\\server\share\x` — and a form with
/// no such equivalent (a volume GUID path) is refused instead of silently falling back to the
/// default directory. `cmd.exe` has no working directory on a UNC share at all (it silently uses
/// another one), so a UNC directory is refused for it.
fn shell_cwd(path: &Path, is_cmd: bool) -> io::Result<std::ffi::OsString> {
    let text = path.to_string_lossy();
    if is_cmd && is_unc(&text) {
        return Err(io::Error::other(format!(
            "cmd.exe cannot use the UNC directory {} as its working directory",
            shown(path).display()
        )));
    }
    let Some(rest) = text.strip_prefix(r"\\?\") else {
        return Ok(path.as_os_str().to_owned());
    };
    if let Some(unc) = rest.strip_prefix(r"UNC\") {
        if unc.is_empty() {
            return Err(io::Error::other(
                "the command directory is an empty UNC path",
            ));
        }
        return Ok(std::ffi::OsString::from(format!(r"\\{unc}")));
    }
    let mut chars = rest.chars();
    let drive = matches!(
        (chars.next(), chars.next()),
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic()
    );
    if !drive {
        return Err(io::Error::other(format!(
            "the command directory {} has no shell-compatible form",
            shown(path).display()
        )));
    }
    Ok(std::ffi::OsString::from(rest))
}

/// A command sandbox: one profile and the recorded grants.
pub struct Sandbox {
    /// `None` when the user turned the sandbox off in Settings: no profile and no grants, the same
    /// pipes, job and suspended start, and the user's own token.
    profile: Option<Profile>,
    /// One volume hint handle per volume, used to resolve recorded identities.
    hints: Vec<(u32, OwnedHandle)>,
    /// Every object whose DACL was changed, recorded as soon as its ACE is written.
    granted: Vec<Record>,
    /// The granted roots, whose current location is walked to clear inherited copies on files the
    /// command created.
    roots: Vec<Record>,
    /// Objects one sandbox may still grant, shared across its command roots.
    budget: usize,
    stats: WalkStats,
    closed: bool,
}

impl Sandbox {
    /// Create the fresh AppContainer profile. Its per-profile storage is the only private
    /// directory: Windows creates it for the container and removes it with the profile. `network`
    /// adds only `internetClient`, for this command's container.
    pub fn new_with_network(network: bool) -> io::Result<Sandbox> {
        Ok(Sandbox {
            profile: Some(Profile::create_with_network(network)?),
            hints: Vec::new(),
            granted: Vec::new(),
            roots: Vec::new(),
            budget: MAX_ENTRIES,
            stats: WalkStats::default(),
            closed: false,
        })
    }

    /// A sandbox with no network capability.
    pub fn new() -> io::Result<Sandbox> {
        Sandbox::new_with_network(false)
    }

    /// No container: the command runs with the user's own file and network access, still
    /// suspended until its kill-on-close job holds it. Nothing is granted and nothing is cleaned.
    pub fn unconfined() -> Sandbox {
        Sandbox {
            profile: None,
            hints: Vec::new(),
            granted: Vec::new(),
            roots: Vec::new(),
            budget: MAX_ENTRIES,
            stats: WalkStats::default(),
            closed: false,
        }
    }

    /// Whether the child runs in an AppContainer.
    pub fn contained(&self) -> bool {
        self.profile.is_some()
    }

    #[cfg(test)]
    fn sid(&self) -> PSID {
        self.profile.as_ref().expect("a contained sandbox").sid()
    }

    fn hint(&self, volume: u32) -> Option<HANDLE> {
        self.hints
            .iter()
            .find(|(candidate, _)| *candidate == volume)
            .map(|(_, handle)| handle.as_raw_handle() as HANDLE)
    }

    fn remember_hint(&mut self, volume: u32, path: &Path) -> Result<(), String> {
        if self.hint(volume).is_some() {
            return Ok(());
        }
        let handle =
            volume_hint(path).map_err(|error| format!("{}: {error}", shown(path).display()))?;
        self.hints.push((volume, handle));
        Ok(())
    }

    pub fn stats(&self) -> WalkStats {
        self.stats
    }

    /// Grant read/write/delete on the approved root `approved` and everything under it.
    ///
    /// The root must still canonicalize to the path the user approved; a root that was renamed or
    /// replaced (including by a junction) is refused before anything is written.
    pub fn grant_read_write(
        &mut self,
        approved: &Path,
        cancelled: &AtomicBool,
    ) -> Result<(), String> {
        let mask = READ_WRITE;
        self.grant(approved, mask, cancelled)
    }

    /// Grant read/execute on the approved root `approved` and everything under it.
    pub fn grant_read_execute(
        &mut self,
        approved: &Path,
        cancelled: &AtomicBool,
    ) -> Result<(), String> {
        let mask = READ_EXECUTE;
        self.grant(approved, mask, cancelled)
    }

    fn grant(&mut self, approved: &Path, mask: u32, cancelled: &AtomicBool) -> Result<(), String> {
        match self.grant_inner(approved, mask, cancelled) {
            Ok(()) => Ok(()),
            Err(error) => {
                // The command will not start: take every entry this sandbox already wrote back
                // out instead of waiting for close, and report a partial undo rather than hiding
                // it. Every failure path — cancellation, a changed root, the walk itself — lands
                // here.
                let mut messages = self.revoke_recorded();
                messages.insert(0, error);
                Err(messages.join("; "))
            }
        }
    }

    fn grant_inner(
        &mut self,
        approved: &Path,
        mask: u32,
        cancelled: &AtomicBool,
    ) -> Result<(), String> {
        if cancelled.load(Ordering::SeqCst) {
            return Err("the sandbox preparation was cancelled".into());
        }
        let Some(sid) = self.profile.as_ref().map(Profile::sid) else {
            return Err(
                "this command runs without the sandbox; there is no container to grant".into(),
            );
        };
        let canonical = std::fs::canonicalize(approved)
            .map_err(|error| format!("{}: {error}", shown(approved).display()))?;
        if canonical != approved {
            return Err(format!(
                "{} changed after approval (now {}); the command was not started",
                shown(approved).display(),
                shown(&canonical).display()
            ));
        }
        let root = open_object(&canonical)
            .map_err(|error| format!("{}: {error}", shown(&canonical).display()))?;
        if !root.directory {
            return Err(format!(
                "{} is not a directory",
                shown(&canonical).display()
            ));
        }
        if root.reparse {
            return Err(format!(
                "{} is now a reparse point; the command was not started",
                shown(&canonical).display()
            ));
        }
        // A file system without file IDs cannot be cleaned up after a rename, so a command is
        // never started on one. The hint is taken on the volume root, outside the granted roots,
        // so it can never pin a workspace object against delete or rename.
        let volume_root = volume_root(&root.final_path).ok_or_else(|| {
            format!(
                "{}: the volume root cannot be determined; the command was not started",
                shown(&canonical).display()
            )
        })?;
        self.remember_hint(root.volume, &volume_root)?;
        let hint = self.hint(root.volume).ok_or("the volume hint is missing")?;
        let reopened = open_by_id(hint, record_of(&root), DESCRIBE_ACCESS)
            .map_err(|error| {
                format!(
                    "{}: this file system does not support file IDs ({error}); the command was not started",
                    shown(&canonical).display()
                )
            })?;
        drop(reopened);

        // Record the root before its own ACE, so every entry is known even if the walk fails on
        // the very first object.
        self.roots.push(record_of(&root));
        let mut apply = |opened: &Opened| {
            set_ace(
                opened.handle.as_raw_handle() as HANDLE,
                sid,
                SET_ACCESS,
                mask,
                opened.directory,
            )?;
            // Record immediately: a later failure still knows about this object.
            self.granted.push(record_of(opened));
            Ok(())
        };
        let deadline = Instant::now() + MAX_PREPARE;
        let stats = walk(
            &root,
            WalkMode::Grant,
            cancelled,
            &mut self.budget,
            deadline,
            &mut apply,
        )?;
        self.stats.granted += stats.granted;
        self.stats.skipped_reparse += stats.skipped_reparse;
        self.stats.skipped_hardlinks += stats.skipped_hardlinks;
        Ok(())
    }

    /// Revoke every recorded entry; used by close and by a grant that failed half way.
    ///
    /// The identity is resolved through `OpenFileById` only to learn the object's current name; the
    /// DACL is then rebuilt on the object's own `CreateFileW` handle and written through
    /// [`write_dacl`], which changes that one object and never propagates an ACE to children.
    /// Neither handle asks for a right the share-mode check tests, so cleanup succeeds even while
    /// another process uses the object.
    fn revoke_recorded(&mut self) -> Vec<String> {
        let Some(sid) = self.profile.as_ref().map(Profile::sid) else {
            return Vec::new();
        };
        let mut errors = Vec::new();
        for record in std::mem::take(&mut self.granted) {
            let Some(hint) = self.hint(record.volume) else {
                errors.push(format!("no volume handle for object {}", record.id));
                continue;
            };
            let resolved = match open_by_id(hint, record, DESCRIBE_ACCESS) {
                Ok(opened) => opened,
                Err(error) if id_is_gone(&error) => continue,
                Err(error) => {
                    errors.push(format!("object {}: {error}", record.id));
                    continue;
                }
            };
            let path = resolved.path.clone();
            // The identity handle itself says whether the object still has a live name. A
            // pending-delete object has no reachable name (and its DACL goes with it), so there
            // is nothing to reopen or revoke. Real query errors are cleanup failures, not skips.
            match is_pending_delete(resolved.handle.as_raw_handle() as HANDLE) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) => {
                    errors.push(format!("object {}: {error}", record.id));
                    continue;
                }
            }
            drop(resolved);
            let opened = match open_object(&path) {
                Ok(opened) => opened,
                Err(error) => {
                    errors.push(format!("{}: {error}", shown(&path).display()));
                    continue;
                }
            };
            if record_of(&opened) != record {
                errors.push(format!(
                    "{} is another object now; its access was not changed",
                    shown(&path).display()
                ));
                continue;
            }
            if let Err(error) = revoke_sid(opened.handle.as_raw_handle() as HANDLE, sid) {
                errors.push(format!("object {}: {error}", record.id));
            }
        }
        errors
    }

    /// Start the sandboxed child, suspended, inside its job, and resume it.
    pub fn launch(
        &self,
        program: &OsStr,
        args: &[String],
        verbatim_last_arg: bool,
        env: &Env,
        cwd: Option<&Path>,
    ) -> io::Result<SandboxedChild> {
        self.launch_on_desktop(program, args, verbatim_last_arg, env, cwd, None)
    }

    /// Set the child's desktop at creation, before any application window can open.
    pub fn launch_on_desktop(
        &self,
        program: &OsStr,
        args: &[String],
        verbatim_last_arg: bool,
        env: &Env,
        cwd: Option<&Path>,
        desktop: Option<&OsStr>,
    ) -> io::Result<SandboxedChild> {
        let mut desktop = desktop.map(wide);
        let mut command_line = command_line(program, args, verbatim_last_arg);
        checked_command_line(&command_line).map_err(io::Error::other)?;
        // As `spawn::start` does for every other process: `cmd.exe` must not find a program by
        // searching the project it runs in, where `git` could be the repository's own `git.cmd`.
        // Added here and not to the approved environment, whose digest a saved rule is bound to.
        let guarded = super::win_exec::cwd_search_guard(&program.to_string_lossy(), env)
            .map(|(name, value)| env.clone().with(name, value));
        let environment = environment_block(guarded.as_ref().unwrap_or(env));
        let program_w = wide(program);
        let is_cmd = Path::new(program)
            .file_name()
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("cmd.exe"));
        let cwd = match cwd {
            Some(path) => Some(shell_cwd(path, is_cmd)?),
            None => None,
        };
        let cwd_w = cwd.as_ref().map(|path| wide(path));

        let inheritable = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 1,
        };
        // SAFETY: plain kernel32 calls around owned handles; every failure path drops what was
        // created so far.
        unsafe {
            let mut read_stdout: HANDLE = std::ptr::null_mut();
            let mut write_stdout: HANDLE = std::ptr::null_mut();
            let mut read_stderr: HANDLE = std::ptr::null_mut();
            let mut write_stderr: HANDLE = std::ptr::null_mut();
            if CreatePipe(&mut read_stdout, &mut write_stdout, &inheritable, 0) == 0 {
                return Err(io::Error::last_os_error());
            }
            let read_out = OwnedHandle::from_raw_handle(read_stdout as _);
            let write_out = OwnedHandle::from_raw_handle(write_stdout as _);
            if CreatePipe(&mut read_stderr, &mut write_stderr, &inheritable, 0) == 0 {
                return Err(io::Error::last_os_error());
            }
            let read_err = OwnedHandle::from_raw_handle(read_stderr as _);
            let write_err = OwnedHandle::from_raw_handle(write_stderr as _);
            // The parent's read ends are not inherited; only the list below is.
            for handle in [&read_out, &read_err] {
                if SetHandleInformation(handle.as_raw_handle() as HANDLE, HANDLE_FLAG_INHERIT, 0)
                    == 0
                {
                    return Err(io::Error::last_os_error());
                }
            }
            let nul = wide(OsStr::new("NUL"));
            let stdin = CreateFileW(
                nul.as_ptr(),
                FILE_GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                &inheritable,
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if stdin == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE || stdin.is_null() {
                return Err(io::Error::last_os_error());
            }
            let stdin = OwnedHandle::from_raw_handle(stdin as _);

            let mut attributes = AttributeList::new(if self.profile.is_some() { 2 } else { 1 })?;
            // The token holds only the capabilities named here, never the ones the profile lists:
            // with none, an approved network command was still denied the network. An empty list
            // is a null pointer; a non-null pointer with a zero count is refused.
            let mut capability_entries = self
                .profile
                .iter()
                .flat_map(|profile| profile.internet.iter())
                .map(Capability::attributes)
                .collect::<Vec<_>>();
            let capabilities = self.profile.as_ref().map(|profile| SECURITY_CAPABILITIES {
                AppContainerSid: profile.sid(),
                Capabilities: if capability_entries.is_empty() {
                    std::ptr::null_mut()
                } else {
                    capability_entries.as_mut_ptr()
                },
                CapabilityCount: capability_entries.len() as u32,
                Reserved: 0,
            });
            // Without a profile the child keeps the user's token: no container attribute at all.
            if let Some(capabilities) = &capabilities {
                attributes.set(
                    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
                    capabilities as *const _ as *const c_void,
                    std::mem::size_of::<SECURITY_CAPABILITIES>(),
                )?;
            }
            let inherited = [
                stdin.as_raw_handle() as HANDLE,
                write_out.as_raw_handle() as HANDLE,
                write_err.as_raw_handle() as HANDLE,
            ];
            attributes.set(
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                inherited.as_ptr() as *const c_void,
                std::mem::size_of_val(&inherited),
            )?;

            let mut startup: STARTUPINFOEXW = std::mem::zeroed();
            startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            startup.StartupInfo.lpDesktop = desktop
                .as_mut()
                .map_or(std::ptr::null_mut(), |s| s.as_mut_ptr());
            startup.StartupInfo.hStdInput = inherited[0];
            startup.StartupInfo.hStdOutput = inherited[1];
            startup.StartupInfo.hStdError = inherited[2];
            startup.lpAttributeList = attributes.raw();

            let mut process: PROCESS_INFORMATION = std::mem::zeroed();
            let created = CreateProcessW(
                program_w.as_ptr(),
                command_line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                EXTENDED_STARTUPINFO_PRESENT
                    | CREATE_SUSPENDED
                    | CREATE_NO_WINDOW
                    | CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr() as *const c_void,
                cwd_w
                    .as_ref()
                    .map(|value| value.as_ptr())
                    .unwrap_or(std::ptr::null()),
                &startup as *const STARTUPINFOEXW as *const STARTUPINFOW,
                &mut process,
            );
            if created == 0 {
                let error = io::Error::last_os_error();
                return Err(error);
            }
            drop(attributes);
            let process_handle = OwnedHandle::from_raw_handle(process.hProcess as _);
            let thread = OwnedHandle::from_raw_handle(process.hThread as _);
            let pid = process.dwProcessId;
            // The child has executed nothing yet: it is suspended and already in its container.
            let supervised = (|| {
                let job = Job::create_kill_on_close()?;
                job.assign(std::os::windows::io::BorrowedHandle::borrow_raw(
                    process_handle.as_raw_handle(),
                ))?;
                // SAFETY: the primary thread of the suspended child; resumed exactly once.
                let previous = ResumeThread(thread.as_raw_handle() as HANDLE);
                if previous == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                Ok::<_, io::Error>(job)
            })();
            let job = match supervised {
                Ok(job) => job,
                Err(error) => {
                    // The child is still suspended, so it has run nothing, but it must be known
                    // gone before the caller cleans up the profile and the ACLs.
                    TerminateProcess(process_handle.as_raw_handle() as HANDLE, 1);
                    let waited =
                        WaitForSingleObject(process_handle.as_raw_handle() as HANDLE, 10_000);
                    if waited != WAIT_OBJECT_0 {
                        return Err(io::Error::other(format!(
                            "could not supervise the sandboxed process ({error}) and could not confirm it ended (wait {waited})"
                        )));
                    }
                    return Err(io::Error::other(format!(
                        "could not supervise the sandboxed process: {error}"
                    )));
                }
            };
            drop(thread);
            let kill = KillHandle::new(pid, Some(job));
            Ok(SandboxedChild {
                process: process_handle,
                pid,
                kill,
                stdout: Some(std::fs::File::from(read_out)),
                stderr: Some(std::fs::File::from(read_err)),
            })
        }
    }

    /// Remove the recorded grants and the inherited copies, then the AppContainer profile.
    ///
    /// Call after the child's job has been killed and reaped. One message per failure, so the
    /// caller can report them; an object whose path now names something else is reported instead
    /// of being touched.
    pub fn close(&mut self) -> Vec<String> {
        if self.closed {
            return Vec::new();
        }
        self.closed = true;
        let Some(sid) = self.profile.as_ref().map(Profile::sid) else {
            return Vec::new();
        };
        // 1. Every object whose DACL this sandbox changed is reopened by its recorded identity, so
        //    a renamed or moved object is still cleaned, a path reused by another object is never
        //    touched, and a deleted identity simply has nothing left to clean.
        let mut errors = self.revoke_recorded();
        // 2. Objects the command created inherited the directory ACE. Their root is reopened by
        //    identity too, so the sweep starts from where the tree really is now.
        let cancelled = AtomicBool::new(false);
        let mut budget = MAX_ENTRIES;
        let deadline = Instant::now() + MAX_PREPARE;
        for record in self.roots.clone() {
            let Some(hint) = self.hint(record.volume) else {
                continue;
            };
            let opened = match open_by_id(hint, record, DESCRIBE_ACCESS) {
                Ok(opened) => opened,
                Err(error) if id_is_gone(&error) => continue,
                Err(error) => {
                    errors.push(format!("granted root {}: {error}", record.id));
                    continue;
                }
            };
            let path = opened.path.clone();
            drop(opened);
            let opened = match open_object(&path) {
                Ok(opened) => opened,
                Err(error) => {
                    errors.push(format!("{}: {error}", shown(&path).display()));
                    continue;
                }
            };
            if record_of(&opened) != record {
                errors.push(format!(
                    "{} is another object now; its access was not changed",
                    shown(&path).display()
                ));
                continue;
            }
            let mut apply = |candidate: &Opened| {
                revoke_sid(candidate.handle.as_raw_handle() as HANDLE, sid).map(|_| ())
            };
            if let Err(error) = walk(
                &opened,
                WalkMode::Cleanup,
                &cancelled,
                &mut budget,
                deadline,
                &mut apply,
            ) {
                errors.push(format!("cleanup of {}: {error}", shown(&path).display()));
            }
        }
        if let Some(Err(error)) = self.profile.as_mut().map(Profile::delete) {
            errors.push(format!("delete the AppContainer profile: {error}"));
        }
        errors
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Delete exactly the directory this sandbox created, without following a reparse point.
/// The child started by [`Sandbox::launch`].
pub struct SandboxedChild {
    process: OwnedHandle,
    pub pid: u32,
    pub kill: KillHandle,
    stdout: Option<std::fs::File>,
    stderr: Option<std::fs::File>,
}

impl SandboxedChild {
    /// Take the stdout read end once; the caller owns it from then on.
    pub fn take_stdout(&mut self) -> Option<std::fs::File> {
        self.stdout.take()
    }

    pub fn take_stderr(&mut self) -> Option<std::fs::File> {
        self.stderr.take()
    }

    /// The exit code when the child has ended, `None` while it runs.
    pub fn try_exit_code(&self) -> io::Result<Option<u32>> {
        // SAFETY: our own process handle.
        let waited = unsafe { WaitForSingleObject(self.process.as_raw_handle() as HANDLE, 0) };
        match waited {
            WAIT_OBJECT_0 => self.exit_code(),
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }

    /// Block up to `timeout_ms` for the child to end.
    pub fn wait_exit_code(&self, timeout_ms: u32) -> io::Result<Option<u32>> {
        // SAFETY: our own process handle.
        let waited =
            unsafe { WaitForSingleObject(self.process.as_raw_handle() as HANDLE, timeout_ms) };
        match waited {
            WAIT_OBJECT_0 => self.exit_code(),
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }

    fn exit_code(&self) -> io::Result<Option<u32>> {
        let mut code = 0u32;
        // SAFETY: our own process handle and a valid out pointer.
        if unsafe { GetExitCodeProcess(self.process.as_raw_handle() as HANDLE, &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(code))
    }
}

/// The attribute list of a `STARTUPINFOEXW`, freed on drop.
struct AttributeList {
    buffer: Vec<usize>,
}

impl AttributeList {
    fn new(count: u32) -> io::Result<AttributeList> {
        let mut size = 0usize;
        // SAFETY: a size query with a null list is the documented first call.
        unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &mut size);
        }
        if size == 0 {
            return Err(io::Error::other("the attribute list size is zero"));
        }
        let words = size.div_ceil(std::mem::size_of::<usize>());
        let mut buffer = vec![0usize; words];
        // SAFETY: the buffer is at least `size` bytes and pointer aligned.
        let ok = unsafe {
            InitializeProcThreadAttributeList(
                buffer.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST,
                count,
                0,
                &mut size,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(AttributeList { buffer })
    }

    fn raw(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST
    }

    fn set(&mut self, attribute: u32, value: *const c_void, size: usize) -> io::Result<()> {
        // SAFETY: the list is initialized, the value outlives the call and the size matches it.
        let ok = unsafe {
            UpdateProcThreadAttribute(
                self.raw(),
                0,
                attribute as usize,
                value,
                size,
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: initialized once above and deleted once here.
        unsafe { DeleteProcThreadAttributeList(self.raw()) };
    }
}

/// `CreateProcessW` rejects a command line longer than 32767 UTF-16 code units including its
/// terminating NUL. Refuse it here with that limit in the message instead of passing it on.
fn checked_command_line(line: &[u16]) -> Result<(), String> {
    if line.len() > 32_767 {
        return Err(format!(
            "the command line is {} UTF-16 code units long; Windows accepts at most 32767 including the terminator, so the command was not started",
            line.len()
        ));
    }
    Ok(())
}

/// The `CreateProcessW` command line: the program, then every argument quoted for
/// `CommandLineToArgvW`, or the pre-quoted `cmd.exe` line passed through unchanged.
fn command_line(program: &OsStr, args: &[String], verbatim_last_arg: bool) -> Vec<u16> {
    let mut line = super::win_exec::quote_windows_arg(&program.to_string_lossy());
    match args.split_last() {
        Some((last, rest)) if verbatim_last_arg => {
            for argument in rest {
                line.push(' ');
                line.push_str(&super::win_exec::quote_windows_arg(argument));
            }
            line.push(' ');
            line.push_str(last);
        }
        _ => {
            for argument in args {
                line.push(' ');
                line.push_str(&super::win_exec::quote_windows_arg(argument));
            }
        }
    }
    wide(OsStr::new(&line))
}

/// A `CREATE_UNICODE_ENVIRONMENT` block: `NAME=VALUE\0…\0\0`.
fn environment_block(env: &Env) -> Vec<u16> {
    let mut block = Vec::new();
    for (name, value) in env.iter() {
        block.extend(OsStr::new(name).encode_wide());
        block.push(u16::from(b'='));
        block.extend(OsStr::new(value).encode_wide());
        block.push(0);
    }
    // One terminator ends the last variable (or opens an empty block) and one ends the block, so
    // an empty environment is still the documented two NULs.
    block.push(0);
    if env.is_empty() {
        block.push(0);
    }
    block
}

/// Whether the token of an open process is an AppContainer token, for the isolation regressions.
#[cfg(test)]
fn process_token_is_app_container(process: HANDLE) -> io::Result<bool> {
    use windows_sys::Win32::Security::{GetTokenInformation, TokenIsAppContainer, TOKEN_QUERY};
    use windows_sys::Win32::System::Threading::OpenProcessToken;
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the process handle is open for the duration of the call.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut value = 0u32;
    let mut length = 0u32;
    // SAFETY: a valid token and a correctly sized out buffer for a BOOL value.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenIsAppContainer,
            &mut value as *mut _ as *mut c_void,
            std::mem::size_of::<u32>() as u32,
            &mut length,
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: opened above.
    unsafe { windows_sys::Win32::Foundation::CloseHandle(token) };
    if ok == 0 {
        return Err(error);
    }
    Ok(value != 0)
}

/// The same question for a pid that this process does not own a handle to.
#[cfg(test)]
fn pid_token_is_app_container(pid: u32) -> bool {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: a plain query open of another process.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return false;
    }
    let result = process_token_is_app_container(process).unwrap_or(false);
    // SAFETY: opened above.
    unsafe { windows_sys::Win32::Foundation::CloseHandle(process) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::env::Env;
    use std::io::Read;

    fn windows_dir() -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
    }

    fn cmd() -> String {
        windows_dir()
            .join("System32")
            .join("cmd.exe")
            .to_string_lossy()
            .into_owned()
    }

    fn powershell() -> String {
        windows_dir()
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe")
            .to_string_lossy()
            .into_owned()
    }

    /// One folder among the modules that a container cannot read, as on the Windows Server image
    /// CI runs on. PowerShell then finds no command by its name, not even `New-PSDrive`, while
    /// importing a module by name still works, so the command bootstrap imports them.
    #[test]
    fn a_powershell_command_starts_with_an_unreadable_module_folder() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let modules = fixture_dir(&fixture.path().join("Modules"));
        let unreadable = modules.join("Unreadable");
        std::fs::create_dir_all(&unreadable).unwrap();
        std::fs::write(unreadable.join("Unreadable.psm1"), "").unwrap();
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        // All application packages may list the modules folder, and nothing below it.
        let granted = std::process::Command::new(windows_dir().join("System32").join("icacls.exe"))
            .arg(plain(&modules))
            .args(["/grant", "*S-1-15-2-1:(RX)"])
            .output()
            .unwrap();
        assert!(granted.status.success(), "{granted:?}");
        let mut env = environment();
        let system = windows_dir().to_string_lossy().into_owned();
        env.set(
            "PSModulePath",
            format!(
                r"{};{system}\System32\WindowsPowerShell\v1.0\Modules",
                plain(&modules)
            ),
        );
        env.set("UNREADABLE", plain(&unreadable));
        let script = crate::native::tools::command::powershell_command(
            Path::new(&plain(&workspace)),
            "try { [IO.Directory]::GetFiles($env:UNREADABLE) | Out-Null; 'readable' } catch { 'denied' }; Write-Output found",
        );
        let program = powershell();
        let (args, verbatim) = argv(&program, &powershell_args_without_imports(&script));
        let mut child = sandbox
            .launch(
                OsStr::new(&program),
                &args,
                verbatim,
                &env,
                Some(&workspace),
            )
            .expect("the sandboxed process starts");
        let (code, stdout, stderr) = run_started(&mut child, Duration::from_secs(60));
        let _ = sandbox.close();
        assert_eq!(code, 0, "{stdout}\n{stderr}");
        assert!(
            stdout.contains("denied"),
            "the folder is unreadable: {stdout}"
        );
        assert!(stdout.contains("found"), "{stdout}\n{stderr}");
    }

    #[test]
    fn the_documented_volume_root_capability_derives_a_sid() {
        let capability =
            Capability::derive(VOLUME_ROOT_CAPABILITY).expect("the documented capability exists");
        assert!(!capability.attributes().Sid.is_null());
    }

    #[test]
    fn the_internet_capability_derives_its_own_sid() {
        let volume = Capability::derive(VOLUME_ROOT_CAPABILITY).unwrap();
        let internet = Capability::derive(INTERNET_CAPABILITY).expect("internetClient exists");
        assert!(!internet.attributes().Sid.is_null());
        assert_ne!(
            volume.attributes().Sid,
            internet.attributes().Sid,
            "network is a capability of its own, not the volume-root one"
        );
    }

    fn environment() -> Env {
        let system = windows_dir().to_string_lossy().into_owned();
        let mut env = Env::new()
            .with("SystemRoot", system.clone())
            .with("windir", system.clone())
            .with(
                "PATH",
                format!("{system}\\System32;{system}\\System32\\WindowsPowerShell\\v1.0"),
            )
            .with("PATHEXT", ".COM;.EXE;.BAT;.CMD")
            .with("ComSpec", format!("{system}\\System32\\cmd.exe"))
            .with(
                "PSModulePath",
                format!("{system}\\System32\\WindowsPowerShell\\v1.0\\Modules"),
            );
        // As a sandboxed command's environment has it (`native::tools::command`).
        env.set("PSModuleAnalysisCachePath", "NUL");
        // `LOCALAPPDATA` is what CreateProcessW needs to build an AppContainer environment; a
        // command still cannot read the folder, it is only a name.
        for name in ["LOCALAPPDATA", "APPDATA", "USERPROFILE"] {
            if let Some(value) = std::env::var_os(name) {
                env.set(name, value.to_string_lossy().into_owned());
            }
        }
        env
    }

    /// The form a script can use: no `\\?\` prefix, so `cmd.exe` and PowerShell see a normal path.
    fn plain(path: &Path) -> String {
        path.to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_owned()
    }

    /// A grant root must be the canonical path, exactly as an approval carries it.
    fn fixture_dir(path: &Path) -> PathBuf {
        std::fs::create_dir_all(path).unwrap();
        std::fs::canonicalize(path).unwrap()
    }

    /// An owned copy of a SID, so a check after [`Sandbox::close`] (which frees the profile SID)
    /// never reads freed memory.
    struct OwnedSid(Vec<u8>);

    impl OwnedSid {
        fn of(sid: PSID) -> OwnedSid {
            // SAFETY: a SID returned by CreateAppContainerProfile.
            let length = unsafe { windows_sys::Win32::Security::GetLengthSid(sid) } as usize;
            assert!(length > 0);
            let mut bytes = vec![0u8; length];
            // SAFETY: the destination has exactly the SID's length.
            let ok = unsafe {
                windows_sys::Win32::Security::CopySid(
                    length as u32,
                    bytes.as_mut_ptr() as PSID,
                    sid,
                )
            };
            assert!(ok != 0);
            OwnedSid(bytes)
        }

        fn ptr(&self) -> PSID {
            self.0.as_ptr() as PSID
        }
    }

    /// Whether the DACL of the open object names `sid`, using the same ACE walk as the removal.
    fn names(handle: HANDLE, sid: PSID) -> bool {
        let mut acl: *mut ACL = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: a valid handle and out pointers; the descriptor is freed below.
        let rc = unsafe {
            GetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut acl,
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        assert_eq!(rc, ERROR_SUCCESS, "the access control list is readable");
        let mut found = false;
        if !acl.is_null() {
            for_each_ace(acl, |_header, ace_sid| {
                if let Some(ace_sid) = ace_sid {
                    // SAFETY: two SID pointers returned by the API.
                    if unsafe { EqualSid(ace_sid, sid) } != 0 {
                        found = true;
                    }
                }
                Ok(())
            })
            .expect("the ACE walk");
        }
        // SAFETY: returned by GetSecurityInfo.
        unsafe { LocalFree(descriptor as HLOCAL) };
        found
    }

    fn file_names(path: &Path, sid: PSID) -> bool {
        let opened = open_object(path).expect("the object opens");
        names(opened.handle.as_raw_handle() as HANDLE, sid)
    }

    /// Run one sandboxed process to its end, then end anything it left in the job.
    fn run(sandbox: &Sandbox, program: &str, args: &[String], cwd: &Path) -> (u32, String, String) {
        run_with_limit(sandbox, program, args, cwd, Duration::from_secs(60))
    }

    fn run_with_limit(
        sandbox: &Sandbox,
        program: &str,
        args: &[String],
        cwd: &Path,
        limit: Duration,
    ) -> (u32, String, String) {
        let (args, verbatim) = argv(program, args);
        let mut child = sandbox
            .launch(
                OsStr::new(program),
                &args,
                verbatim,
                &environment(),
                Some(cwd),
            )
            .expect("the sandboxed process starts");
        run_started(&mut child, limit)
    }

    fn run_started(child: &mut SandboxedChild, limit: Duration) -> (u32, String, String) {
        let mut stdout = child.take_stdout().expect("stdout");
        let mut stderr = child.take_stderr().expect("stderr");
        let out = std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stdout.read_to_end(&mut buffer);
            String::from_utf8_lossy(&buffer).into_owned()
        });
        let err = std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stderr.read_to_end(&mut buffer);
            String::from_utf8_lossy(&buffer).into_owned()
        });
        let deadline = Instant::now() + limit;
        let code = loop {
            if let Some(code) = child.try_exit_code().expect("exit code") {
                break code;
            }
            assert!(
                Instant::now() < deadline,
                "the sandboxed process did not end within {limit:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        // Nothing may outlive the tool call: end the job, then wait for the pipes to close.
        child.kill.kill_tree_force();
        child.kill.mark_exited();
        let _ = child.wait_exit_code(5_000);
        (
            code,
            out.join().unwrap_or_default(),
            err.join().unwrap_or_default(),
        )
    }

    fn encoded(script: &str) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(
            script
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<u8>>(),
        )
    }

    /// As `native::tools::command` starts PowerShell: naming a command need not load its module.
    fn powershell_args(script: &str) -> Vec<String> {
        powershell_args_without_imports(&format!(
            "Import-Module Microsoft.PowerShell.Management, Microsoft.PowerShell.Utility; {script}"
        ))
    }

    fn powershell_args_without_imports(script: &str) -> Vec<String> {
        vec![
            "-NoLogo".into(),
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-EncodedCommand".into(),
            encoded(script),
        ]
    }

    fn cmd_args(script: &str) -> Vec<String> {
        // The same shape `native::tools::command` uses for `cmd`: a pre-quoted verbatim line after
        // `/d /v:off /s /c`, so `/s` strips exactly that outer pair.
        vec![
            "/d".into(),
            "/v:off".into(),
            "/s".into(),
            "/c".into(),
            format!("\"{script}\""),
        ]
    }

    /// Launch with the platform's real argv shape: `cmd` passes its pre-quoted line verbatim.
    fn argv(program: &str, args: &[String]) -> (Vec<String>, bool) {
        let verbatim = program.to_ascii_lowercase().ends_with("cmd.exe");
        (args.to_vec(), verbatim)
    }

    const DENIED: &str = "Access is denied";

    /// The whole DACL of an object, byte for byte, for an unchanged-access assertion.
    fn descriptor_bytes(path: &Path) -> Vec<u8> {
        use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
        let path_w = wide(path.as_os_str());
        let mut acl: *mut ACL = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: the path buffer outlives the call; the descriptor is freed below.
        let rc = unsafe {
            GetNamedSecurityInfoW(
                path_w.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut acl,
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        assert_eq!(rc, ERROR_SUCCESS, "{}", path.display());
        // SAFETY: a descriptor returned by the API above.
        let length =
            unsafe { windows_sys::Win32::Security::GetSecurityDescriptorLength(descriptor) }
                as usize;
        // SAFETY: the descriptor is valid for `length` bytes.
        let bytes = unsafe { std::slice::from_raw_parts(descriptor as *const u8, length) }.to_vec();
        // SAFETY: returned by GetNamedSecurityInfoW.
        unsafe { LocalFree(descriptor as HLOCAL) };
        bytes
    }

    /// The object's DACL as SDDL text, including its control flags (`P`, `AI`) and each ACE's
    /// inherited flag (`ID`).
    fn dacl_sddl(path: &Path) -> String {
        use windows_sys::Win32::Security::Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW, GetNamedSecurityInfoW,
        };
        let path_w = wide(path.as_os_str());
        let mut acl: *mut ACL = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: the path buffer outlives the call; the descriptor is freed below.
        let rc = unsafe {
            GetNamedSecurityInfoW(
                path_w.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut acl,
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        assert_eq!(rc, ERROR_SUCCESS, "{}", path.display());
        let mut text: *mut u16 = std::ptr::null_mut();
        let mut length = 0_u32;
        // SAFETY: the descriptor is valid; `SDDL_REVISION_1` is 1 and the returned string is
        // freed below.
        let ok = unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                descriptor,
                1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                &mut length,
            )
        };
        // SAFETY: returned by GetNamedSecurityInfoW.
        unsafe { LocalFree(descriptor as HLOCAL) };
        assert!(ok != 0, "{}", path.display());
        // SAFETY: `length` characters returned by the conversion above (it may include the
        // terminating NUL).
        let value = unsafe { std::slice::from_raw_parts(text, length as usize) };
        let sddl = String::from_utf16_lossy(value)
            .trim_end_matches('\0')
            .to_owned();
        // SAFETY: the string returned by the conversion above.
        unsafe { LocalFree(text as HLOCAL) };
        sddl
    }

    /// Set the DACL's control flags (`P`, `AI`) without changing its entries, for a fixture whose
    /// state must be known exactly. Test-only; the product writes flags through `write_dacl`.
    fn set_dacl_flags(path: &Path, flags: u16) {
        use windows_sys::Win32::Security::Authorization::GetNamedSecurityInfoW;
        let path_w = wide(path.as_os_str());
        let mut acl: *mut ACL = std::ptr::null_mut();
        let mut source: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: the path buffer outlives the call; the descriptor is freed below.
        let rc = unsafe {
            GetNamedSecurityInfoW(
                path_w.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut acl,
                std::ptr::null_mut(),
                &mut source,
            )
        };
        assert_eq!(rc, ERROR_SUCCESS, "{}", path.display());
        let mut descriptor: SECURITY_DESCRIPTOR = unsafe { std::mem::zeroed() };
        let descriptor_ptr = &mut descriptor as *mut SECURITY_DESCRIPTOR as PSECURITY_DESCRIPTOR;
        // SAFETY: a correctly sized, zeroed descriptor and the ACL read above.
        assert_ne!(
            unsafe { InitializeSecurityDescriptor(descriptor_ptr, SECURITY_DESCRIPTOR_REVISION) },
            0
        );
        assert_ne!(
            unsafe { SetSecurityDescriptorDacl(descriptor_ptr, 1, acl, 0) },
            0
        );
        // `SetKernelObjectSecurity` drops `AI` unless the request bit is set with it; the product
        // write carries both, so the fixture must too (measured: `AI` alone → `D:`, `AR`+`AI` →
        // `D:AI`).
        let wanted = flags & (SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED);
        let set = if wanted & SE_DACL_AUTO_INHERITED != 0 {
            wanted | SE_DACL_AUTO_INHERIT_REQ
        } else {
            wanted
        };
        assert_ne!(
            unsafe {
                SetSecurityDescriptorControl(
                    descriptor_ptr,
                    SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED | SE_DACL_AUTO_INHERIT_REQ,
                    set,
                )
            },
            0
        );
        let opened = open_object(path).expect("the fixture object opens");
        // SAFETY: a valid handle with `WRITE_DAC` and an absolute descriptor that outlives the call;
        // `P` is set, so this cannot walk the tree.
        let ok = unsafe {
            SetKernelObjectSecurity(
                opened.handle.as_raw_handle() as HANDLE,
                DACL_SECURITY_INFORMATION,
                descriptor_ptr,
            )
        };
        // SAFETY: returned by GetNamedSecurityInfoW.
        unsafe { LocalFree(source as HLOCAL) };
        assert!(ok != 0, "{}", path.display());
    }

    /// One SID as SDDL spells it (`S-1-…`), so a DACL's text can be compared entry by entry.
    ///
    /// windows-sys does not export `ConvertSidToStringSidW` under the features this crate enables,
    /// and the format is fixed: revision, sub-authority count, a 48-bit big-endian identifier
    /// authority, then the sub-authorities as little-endian `u32`s.
    fn sid_string(sid: PSID) -> String {
        let bytes = sid as *const u8;
        // SAFETY: a valid SID, as the callers hold one from CreateAppContainerProfile.
        let revision = unsafe { *bytes };
        let count = unsafe { *bytes.add(1) } as usize;
        let mut authority = 0_u64;
        for offset in 0..6 {
            authority = (authority << 8) | u64::from(unsafe { *bytes.add(2 + offset) });
        }
        let mut text = format!("S-{revision}-{authority}");
        for index in 0..count {
            let mut word = [0_u8; 4];
            for (offset, byte) in word.iter_mut().enumerate() {
                // SAFETY: the SID holds `count` sub-authorities after its 8-byte header.
                *byte = unsafe { *bytes.add(8 + index * 4 + offset) };
            }
            text.push_str(&format!("-{}", u32::from_le_bytes(word)));
        }
        text
    }

    /// The DACL text with every ACE that names `sid` removed; every other ACE keeps its text and
    /// its order.
    fn sddl_without_aces_naming(sddl: &str, sid: &str) -> String {
        let mut out = String::new();
        let mut rest = sddl;
        while let Some(open) = rest.find('(') {
            out.push_str(&rest[..open]);
            let Some(close) = rest[open..].find(')') else {
                break;
            };
            let end = open + close;
            let ace = &rest[open..=end];
            if !ace.contains(sid) {
                out.push_str(ace);
            }
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        out
    }

    /// A second, live AppContainer identity: a principal that has nothing to do with a sandbox
    /// under test, so an object can carry a deliberately foreign inherited ACE without handing its
    /// access to every AppContainer on the machine.
    fn foreign_profile() -> Profile {
        Profile::create().expect("a second AppContainer profile")
    }

    /// Give `path` an inheritable ACE for `sid`, as another sandbox's grant would.
    fn inheritable_ace(path: &Path, sid: PSID) {
        let opened = open_object(path).unwrap();
        set_ace(
            opened.handle.as_raw_handle() as HANDLE,
            sid,
            SET_ACCESS,
            READ_EXECUTE,
            true,
        )
        .unwrap();
    }

    /// Turn an empty directory into a junction to `target`, keeping the directory's own identity.
    fn set_mount_point(directory: &Path, target: &Path) -> io::Result<()> {
        use windows_sys::Win32::System::IO::DeviceIoControl;
        const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
        const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
        let substitute: Vec<u16> = format!(r"\??\{}", plain(target)).encode_utf16().collect();
        let print: Vec<u16> = plain(target).encode_utf16().collect();
        let mut data = vec![0u8; 16 + (substitute.len() + 1 + print.len() + 1) * 2];
        data[0..4].copy_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
        let length = (data.len() - 8) as u16;
        data[4..6].copy_from_slice(&length.to_le_bytes());
        data[8..10].copy_from_slice(&0u16.to_le_bytes());
        data[10..12].copy_from_slice(&((substitute.len() * 2) as u16).to_le_bytes());
        data[12..14].copy_from_slice(&((substitute.len() * 2 + 2) as u16).to_le_bytes());
        data[14..16].copy_from_slice(&((print.len() * 2) as u16).to_le_bytes());
        let mut at = 16;
        for word in substitute {
            data[at..at + 2].copy_from_slice(&word.to_le_bytes());
            at += 2;
        }
        at += 2;
        for word in print {
            data[at..at + 2].copy_from_slice(&word.to_le_bytes());
            at += 2;
        }
        let opened = open_with(directory, FILE_GENERIC_WRITE)?;
        let mut returned = 0u32;
        // SAFETY: a valid handle, a correctly sized reparse buffer and no overlapped I/O.
        let ok = unsafe {
            DeviceIoControl(
                opened.handle.as_raw_handle() as HANDLE,
                FSCTL_SET_REPARSE_POINT,
                data.as_ptr() as *const c_void,
                data.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// One-shot test hook: run `action` just before the grant walk opens `path`.
    type OpenHook = (PathBuf, Box<dyn FnMut(&Path) + Send>);

    static BEFORE_OPEN: Mutex<Option<OpenHook>> = Mutex::new(None);

    pub(super) fn before_open(path: &Path) {
        let mut slot = BEFORE_OPEN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let fire = slot
            .as_ref()
            .is_some_and(|(target, _)| target.as_path() == path);
        if fire {
            let (_, mut action) = slot.take().expect("armed");
            drop(slot);
            action(path);
        }
    }

    fn arm_before_open(path: &Path, action: impl FnMut(&Path) + Send + 'static) {
        *BEFORE_OPEN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) =
            Some((path.to_owned(), Box::new(action)));
    }

    fn opened_stamp(path: &Path) -> crate::search::fs::FileStamp {
        let opened = open_object(path).unwrap();
        let file = std::fs::File::from(opened.handle);
        crate::search::fs::stamp_file(&file).unwrap()
    }

    fn basic_info(handle: HANDLE) -> FILE_BASIC_INFO {
        let mut info: FILE_BASIC_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: a valid handle and a correctly sized out struct.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileBasicInfo,
                &mut info as *mut FILE_BASIC_INFO as *mut std::ffi::c_void,
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        };
        assert_ne!(ok, 0, "basic info: {}", io::Error::last_os_error());
        info
    }

    fn restore_last_write(handle: HANDLE, value: i64) {
        let info = FILE_BASIC_INFO {
            CreationTime: 0,
            LastAccessTime: 0,
            LastWriteTime: value,
            ChangeTime: 0,
            FileAttributes: 0,
        };
        // SAFETY: a valid handle and a correctly sized FILE_BASIC_INFO.
        let ok = unsafe {
            SetFileInformationByHandle(
                handle,
                FileBasicInfo,
                &info as *const FILE_BASIC_INFO as *const std::ffi::c_void,
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        };
        assert_ne!(ok, 0, "set last write: {}", io::Error::last_os_error());
    }

    #[test]
    fn acl_grant_and_revoke_keep_stamps_and_a_suppressed_handle_does_not_hide_an_external_write() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let file = workspace.join("data.txt");
        std::fs::write(&file, "dirty").unwrap();
        let file_before = crate::search::fs::stamp(&file).unwrap();
        let directory_before = opened_stamp(&workspace);

        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(
            crate::search::fs::stamp(&file).unwrap(),
            file_before,
            "the grant must not move the file change time"
        );
        assert_eq!(
            opened_stamp(&workspace),
            directory_before,
            "the grant must not move the directory change time"
        );
        assert!(sandbox.close().is_empty());
        assert_eq!(crate::search::fs::stamp(&file).unwrap(), file_before);
        assert_eq!(opened_stamp(&workspace), directory_before);

        // A handle with suppression active must not hide a normal writer's change time: write the
        // same bytes through another handle and put the last-write time back. The full stamp still
        // differs through the change time, so checkpoints keep detecting restored-mtime rewrites.
        let observed = open_object(&file).unwrap();
        let observed_handle = observed.handle.as_raw_handle() as HANDLE;
        suppress_change_time(observed_handle).unwrap();
        let original_write = basic_info(observed_handle).LastWriteTime;
        {
            use std::io::Write as _;
            let mut writer = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
            writer.write_all(b"dirty").unwrap();
            writer.flush().unwrap();
            restore_last_write(writer.as_raw_handle() as HANDLE, original_write);
        }
        let after = crate::search::fs::stamp(&file).unwrap();
        assert_eq!(after.identity, file_before.identity);
        assert_ne!(
            after.signature, file_before.signature,
            "an external same-byte write with restored mtime still moves the change time"
        );
    }

    #[test]
    fn a_child_reads_and_writes_the_granted_tree_and_is_denied_everything_outside() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let outside = fixture_dir(&fixture.path().join("outside"));
        std::fs::write(workspace.join("inside.txt"), "inside").unwrap();
        std::fs::write(outside.join("secret.txt"), "secret").unwrap();

        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        let sid = OwnedSid::of(sandbox.sid());

        // Pre-existing files are granted one by one, so this proves the walk, not inheritance.
        assert!(file_names(&workspace.join("inside.txt"), sid.ptr()));
        assert!(!file_names(&outside.join("secret.txt"), sid.ptr()));

        let script = format!(
            "type \"{}\" & echo written>\"{}\" & echo rel>relative.txt & type \"{}\" & echo x>\"{}\"",
            plain(&workspace.join("inside.txt")),
            plain(&workspace.join("new.txt")),
            plain(&outside.join("secret.txt")),
            plain(&outside.join("new.txt")),
        );
        let (_, stdout, stderr) = run(&sandbox, &cmd(), &cmd_args(&script), &workspace);
        let output = format!("{stdout}{stderr}");
        assert!(stdout.contains("inside"), "{output}");
        assert_eq!(
            std::fs::read_to_string(workspace.join("new.txt"))
                .unwrap()
                .trim(),
            "written"
        );
        // The canonical (verbatim) workspace path is the launch cwd, and a relative write lands in
        // it: the production launch normalizes the cwd for the shell.
        assert_eq!(
            std::fs::read_to_string(workspace.join("relative.txt"))
                .unwrap()
                .trim(),
            "rel",
            "the shell ran in the granted workspace"
        );
        assert!(
            !stdout.contains("secret"),
            "the outside file must not be read"
        );
        assert!(
            output.contains(DENIED) || output.contains("The system cannot find the path"),
            "{output}"
        );
        assert_eq!(
            std::fs::read_to_string(outside.join("secret.txt")).unwrap(),
            "secret"
        );
        assert!(!outside.join("new.txt").exists(), "no write outside");

        // Delete and recreate one command, through the file API a build tool uses. `cmd`'s own
        // `del`/`ren`/`attrib` are refused for granted files by this Windows build's AppContainer
        // even with Full Control on the object, so the shell path is covered by the read, create
        // and relative-write cases above and the delete is driven directly.
        let delete_recreate = format!(
            "[IO.File]::Delete('{p}'); [IO.File]::WriteAllText('{p}', 'recreated'); Write-Output ([IO.File]::ReadAllText('{p}'))",
            p = workspace.join("inside.txt").display()
        );
        let (_, stdout, stderr) = run(
            &sandbox,
            &powershell(),
            &powershell_args(&delete_recreate),
            &workspace,
        );
        assert!(
            stdout.contains("recreated"),
            "delete and recreate in one command: {stdout}{stderr}"
        );
        assert_eq!(
            std::fs::read_to_string(workspace.join("inside.txt")).unwrap(),
            "recreated"
        );

        assert!(sandbox.close().is_empty());
        assert!(
            !file_names(&workspace.join("inside.txt"), sid.ptr()),
            "the recreated file's inherited ACE is removed"
        );
    }

    #[test]
    fn a_directory_ace_does_not_reach_an_existing_child() {
        let fixture = tempfile::tempdir().unwrap();
        let directory = fixture_dir(&fixture.path().join("dir"));
        std::fs::write(directory.join("child.txt"), "child").unwrap();
        let sandbox = Sandbox::new().unwrap();
        let sid = OwnedSid::of(sandbox.sid());

        // Only the directory is granted, exactly as the grant walk would write it.
        let opened = open_object(&directory).unwrap();
        set_ace(
            opened.handle.as_raw_handle() as HANDLE,
            sid.ptr(),
            SET_ACCESS,
            READ_WRITE,
            true,
        )
        .unwrap();
        assert!(names(opened.handle.as_raw_handle() as HANDLE, sid.ptr()));
        // The existing child was not stamped: `write_dacl` replaces this one object's descriptor
        // through `SetKernelObjectSecurity`, which never propagates. The share-check-free access
        // mask must not bring back the old `SetSecurityInfo` behaviour.
        assert!(!file_names(&directory.join("child.txt"), sid.ptr()));

        let (_, stdout, stderr) = run(
            &sandbox,
            &cmd(),
            &cmd_args(&format!(
                "type \"{}\"",
                directory.join("child.txt").display()
            )),
            &directory,
        );
        assert!(
            format!("{stdout}{stderr}").contains(DENIED),
            "{stdout}{stderr}"
        );
        revoke_sid(opened.handle.as_raw_handle() as HANDLE, sid.ptr()).unwrap();
        assert!(!file_names(&directory, sid.ptr()));
    }

    /// A grant and its revoke leave the object's own DACL state untouched: the entries inherited
    /// from the parent stay marked inherited (`ID`), a protected (`P`) and auto-inherited (`AI`)
    /// DACL keeps both flags, and no entry moves.
    #[test]
    fn a_grant_and_revoke_leave_an_inherited_protected_dacl_identical() {
        let fixture = tempfile::tempdir().unwrap();
        let parent = fixture_dir(&fixture.path().join("parent"));
        let foreign = foreign_profile();
        let foreign_sid = OwnedSid::of(foreign.sid());
        inheritable_ace(&parent, foreign_sid.ptr());
        // A child takes the auto-inherit flag from its parent, and a temp folder need not have it:
        // Windows Server's is `D:P(...)`.
        set_dacl_flags(&parent, SE_DACL_AUTO_INHERITED);

        // Every object is created under the parent, so the parent's entry is inherited (`ID`).
        let make = |name: &str| {
            let directory = fixture_dir(&parent.join(name));
            let file = directory.join("child.txt");
            std::fs::write(&file, "child").unwrap();
            (directory, file)
        };
        // Ordinary inherited DACLs: `D:AI(...)`.
        let (plain_dir, plain_file) = make("plain");
        // A protected, auto-inherited DACL: `D:PAI(...)`.
        let (protected_dir, protected_file) = make("protected");
        for path in [&protected_dir, &protected_file] {
            set_dacl_flags(path, SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED);
        }
        // A DACL with no flags at all: `D:(...)`.
        let (bare_dir, bare_file) = make("bare");
        for path in [&bare_dir, &bare_file] {
            set_dacl_flags(path, 0);
        }

        let flags = |sddl: &str| sddl[..sddl.find('(').unwrap_or(sddl.len())].to_owned();
        let plain = [&plain_dir, &plain_file].map(|path| dacl_sddl(path));
        let protected = [&protected_dir, &protected_file].map(|path| dacl_sddl(path));
        let bare = [&bare_dir, &bare_file].map(|path| dacl_sddl(path));
        for (label, sddl) in [("plain dir", &plain[0]), ("plain file", &plain[1])] {
            let prefix = flags(sddl);
            assert!(prefix.contains("AI"), "{label} is auto-inherited: {sddl}");
            assert!(!prefix.contains('P'), "{label} is not protected: {sddl}");
            assert!(
                sddl.contains("ID"),
                "{label} keeps the inherited entry: {sddl}"
            );
        }
        for (label, sddl) in [
            ("protected dir", &protected[0]),
            ("protected file", &protected[1]),
        ] {
            let prefix = flags(sddl);
            assert!(prefix.contains('P'), "{label} is protected: {sddl}");
            assert!(prefix.contains("AI"), "{label} is auto-inherited: {sddl}");
            assert!(
                sddl.contains("ID"),
                "{label} keeps the inherited entry: {sddl}"
            );
        }
        for (label, sddl) in [("bare dir", &bare[0]), ("bare file", &bare[1])] {
            assert_eq!(flags(sddl), "D:", "{label} has no flags: {sddl}");
            assert!(
                sddl.contains("ID"),
                "{label} keeps the inherited entry: {sddl}"
            );
        }

        let mut sandbox = Sandbox::new().unwrap();
        for root in [&plain_dir, &protected_dir, &bare_dir] {
            sandbox
                .grant_read_write(root, &AtomicBool::new(false))
                .unwrap();
        }
        let sid = OwnedSid::of(sandbox.sid());
        let all = [
            plain_dir.clone(),
            plain_file.clone(),
            protected_dir.clone(),
            protected_file.clone(),
            bare_dir.clone(),
            bare_file.clone(),
        ];
        for path in &all {
            assert!(file_names(path, sid.ptr()), "granted: {}", path.display());
        }
        let errors = sandbox.close();
        assert!(errors.is_empty(), "{errors:?}");
        for (path, before) in all
            .iter()
            .zip(plain.iter().chain(protected.iter()).chain(bare.iter()))
        {
            assert_eq!(
                &dacl_sddl(path),
                before,
                "the DACL is exactly what the parent left, including P/AI and order: {}",
                path.display()
            );
        }
        for path in &all {
            assert!(!file_names(path, sid.ptr()), "revoked: {}", path.display());
        }
    }

    /// Removal rebuilds the DACL instead of asking `SetEntriesInAclW` to revoke: an inherited (`ID`)
    /// entry must go too, only the sandbox's entries may disappear, and every other ACE keeps its
    /// text and order — with the parent still naming the SID and with the parent no longer naming
    /// it (a stale inherited entry).
    #[test]
    fn revoking_removes_the_sandbox_aces_and_leaves_the_rest_verbatim() {
        for parent_names_sid in [true, false] {
            let fixture = tempfile::tempdir().unwrap();
            let mut sandbox = Sandbox::new().unwrap();
            let sandbox_sid = OwnedSid::of(sandbox.sid());
            let parent = fixture_dir(&fixture.path().join("parent"));
            // Two inherited entries: the sandbox's and another principal's.
            inheritable_ace(&parent, sandbox_sid.ptr());
            let other = foreign_profile();
            let other_sid = OwnedSid::of(other.sid());
            inheritable_ace(&parent, other_sid.ptr());
            let root = fixture_dir(&parent.join("root"));
            let file = root.join("file.txt");
            std::fs::write(&file, "text").unwrap();
            // A third principal, explicit (not inherited) on the file.
            let third = foreign_profile();
            let third_sid = OwnedSid::of(third.sid());
            let opened = open_object(&file).unwrap();
            set_ace(
                opened.handle.as_raw_handle() as HANDLE,
                third_sid.ptr(),
                SET_ACCESS,
                READ_EXECUTE,
                false,
            )
            .unwrap();
            drop(opened);
            if !parent_names_sid {
                let opened = open_object(&parent).unwrap();
                assert!(
                    revoke_sid(opened.handle.as_raw_handle() as HANDLE, sandbox_sid.ptr()).unwrap()
                );
                assert!(!names(
                    opened.handle.as_raw_handle() as HANDLE,
                    sandbox_sid.ptr()
                ));
            }

            let before = dacl_sddl(&file);
            let sandbox_text = sid_string(sandbox_sid.ptr());
            let other_text = sid_string(other_sid.ptr());
            let third_text = sid_string(third_sid.ptr());
            assert!(
                before.contains(&sandbox_text),
                "the file inherited the sandbox entry: {before}"
            );
            assert!(before.contains(&other_text), "{before}");
            assert!(before.contains(&third_text), "{before}");

            sandbox
                .grant_read_write(&root, &AtomicBool::new(false))
                .unwrap();
            // What the kernel holds with the grant in place; the revoke must leave exactly this
            // minus the sandbox's entries.
            let during = dacl_sddl(&file);
            assert!(during.contains(&sandbox_text), "{during}");
            let expected = sddl_without_aces_naming(&during, &sandbox_text);
            let errors = sandbox.close();
            assert!(errors.is_empty(), "{errors:?}");
            let after = dacl_sddl(&file);
            assert_eq!(
                after, expected,
                "only the sandbox's ACEs are gone (parent names the SID: {parent_names_sid})"
            );
            assert!(!after.contains(&sandbox_text), "{after}");
            assert!(after.contains(&other_text), "{after}");
            assert!(after.contains(&third_text), "{after}");
        }
    }

    /// A directory another process holds the way a shell holds its working directory: share read
    /// and write, no delete. Opening it with `MAXIMUM_ALLOWED` asked for `DELETE` and failed with
    /// "being used by another process"; the grant, the command and the cleanup must all succeed.
    #[test]
    fn a_directory_held_as_a_working_directory_can_still_be_granted_and_cleaned() {
        use std::os::windows::fs::OpenOptionsExt;
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let _held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(&workspace)
            .expect("a handle like a process's working directory");

        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .expect("the grant opens a held working directory");
        let sid = OwnedSid::of(sandbox.sid());
        let (_, stdout, stderr) = run(
            &sandbox,
            &cmd(),
            &cmd_args("echo held-root-ok>ok.txt & type ok.txt"),
            &workspace,
        );
        assert!(stdout.contains("held-root-ok"), "{stdout}{stderr}");
        let errors = sandbox.close();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!file_names(&workspace, sid.ptr()), "the root's ACE is gone");
        assert!(
            !file_names(&workspace.join("ok.txt"), sid.ptr()),
            "the created file's inherited ACE is gone"
        );
    }

    /// A real child process whose working directory is the granted root, running while the grant
    /// and the cleanup happen.
    #[test]
    fn a_child_process_with_its_cwd_in_the_root_does_not_block_the_grant() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let mut child = std::process::Command::new(powershell())
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 10",
            ])
            .current_dir(&workspace)
            .spawn()
            .expect("a real child process in the workspace");
        // The child takes its working directory at creation; give it a moment to be running.
        std::thread::sleep(Duration::from_millis(300));

        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .expect("a child's working directory does not block the grant");
        let sid = OwnedSid::of(sandbox.sid());
        let (_, stdout, stderr) = run(
            &sandbox,
            &cmd(),
            &cmd_args("echo child-cwd-ok>ok.txt & type ok.txt"),
            &workspace,
        );
        assert!(stdout.contains("child-cwd-ok"), "{stdout}{stderr}");
        let errors = sandbox.close();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!file_names(&workspace, sid.ptr()));
        let _ = child.kill();
        let _ = child.wait();
    }

    /// A file in the tree held with no sharing at all, during the grant and the cleanup.
    #[test]
    fn a_file_held_without_sharing_can_still_be_granted_and_cleaned() {
        use std::os::windows::fs::OpenOptionsExt;
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let held_path = workspace.join("held.txt");
        std::fs::write(&held_path, "held").unwrap();
        let _held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&held_path)
            .expect("an exclusive handle on a file in the tree");

        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .expect("an exclusively held file does not block the grant");
        let sid = OwnedSid::of(sandbox.sid());
        assert!(
            file_names(&held_path, sid.ptr()),
            "the held file itself was granted"
        );
        let (_, stdout, stderr) = run(&sandbox, &cmd(), &cmd_args("echo held-file-ok"), &workspace);
        assert!(stdout.contains("held-file-ok"), "{stdout}{stderr}");
        let errors = sandbox.close();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!file_names(&held_path, sid.ptr()));
    }

    #[test]
    fn created_files_inherit_access_and_cleanup_removes_it_even_through_a_new_hardlink() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        let sid = OwnedSid::of(sandbox.sid());

        let (_, stdout, stderr) = run(
            &sandbox,
            &cmd(),
            &cmd_args("echo hello>created.txt & type created.txt"),
            &workspace,
        );
        assert!(stdout.contains("hello"), "{stdout}{stderr}");
        assert!(
            file_names(&workspace.join("created.txt"), sid.ptr()),
            "the new file inherited the directory ACE"
        );
        // A second name created after the grant: cleanup must still reach it although the grant
        // walk skips hardlinked files.
        let linked = workspace.join("linked.txt");
        std::fs::hard_link(workspace.join("created.txt"), &linked).unwrap();
        assert!(file_names(&linked, sid.ptr()));

        assert!(sandbox.close().is_empty());
        assert!(
            !file_names(&workspace.join("created.txt"), sid.ptr()),
            "cleanup removed the inherited ACE"
        );
        assert!(
            !file_names(&linked, sid.ptr()),
            "cleanup reached the new hardlink too"
        );
        assert!(!file_names(&workspace, sid.ptr()));
    }

    #[test]
    fn an_existing_granted_file_can_be_overwritten_renamed_and_deleted() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        std::fs::write(workspace.join("data.txt"), "old").unwrap();
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();

        // A retained `READ_CONTROL|WRITE_DAC` handle must not block the child's own open.
        let (_, stdout, stderr) = run(
            &sandbox,
            &powershell(),
            &powershell_args(&format!(
                "$p='{}'; Set-Content -LiteralPath $p -Value 'new' -NoNewline; Rename-Item -LiteralPath $p -NewName 'moved.txt'; Get-Content -LiteralPath '{}' -Raw; Remove-Item -LiteralPath '{}'",
                workspace.join("data.txt").display(),
                workspace.join("moved.txt").display(),
                workspace.join("moved.txt").display()
            )),
            &workspace,
        );
        assert!(stdout.contains("new"), "{stdout}{stderr}");
        assert!(!workspace.join("moved.txt").exists());
        let errors = sandbox.close();
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn a_file_deleted_and_recreated_during_the_command_is_cleaned() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        std::fs::write(workspace.join("data.txt"), "old").unwrap();
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        let (_, stdout, stderr) = run(
            &sandbox,
            &cmd(),
            &cmd_args("del data.txt & echo new>data.txt & type data.txt"),
            &workspace,
        );
        assert!(stdout.contains("new"), "{stdout}{stderr}");
        let errors = sandbox.close();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(
            !file_names(&workspace.join("data.txt"), sid.ptr()),
            "the recreated file's inherited entry must be removed"
        );
    }

    #[test]
    fn a_live_directory_named_like_the_deleted_store_is_still_cleaned() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let nested = workspace.join("$Extend").join("$Deleted");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("live.txt"), "live").unwrap();
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        assert!(
            file_names(&nested.join("live.txt"), sid.ptr()),
            "a live nested directory with those names is granted normally"
        );
        let (_, stdout, stderr) = run(
            &sandbox,
            &cmd(),
            &cmd_args(&format!("type \"{}\"", nested.join("live.txt").display())),
            &workspace,
        );
        assert!(stdout.contains("live"), "{stdout}{stderr}");
        let errors = sandbox.close();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(
            !file_names(&nested.join("live.txt"), sid.ptr()),
            "the live object must not be skipped by a path-name heuristic"
        );
    }

    #[test]
    fn a_hardlink_to_an_outside_file_is_not_granted_and_the_outside_acl_is_unchanged() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let outside = fixture_dir(&fixture.path().join("outside"));

        // The file carries an ACE inherited from its own directory, for a live principal that has
        // nothing to do with any sandbox under test.
        let inherited_foreign = foreign_profile();
        let inherited_sid = OwnedSid::of(inherited_foreign.sid());
        inheritable_ace(&outside, inherited_sid.ptr());
        std::fs::write(outside.join("secret.txt"), "secret").unwrap();
        let inherited_before = descriptor_bytes(&outside.join("secret.txt"));

        // `CreateHardLinkW` does not modify the security descriptor, so the second name must leave
        // the inode's DACL exactly as it was.
        std::fs::hard_link(outside.join("secret.txt"), workspace.join("hard.txt")).unwrap();
        let after_link = descriptor_bytes(&outside.join("secret.txt"));
        assert_eq!(
            inherited_before, after_link,
            "creating the hard link left the inode's DACL alone"
        );

        // A second foreign principal, this time with an explicit ACE on the shared inode.
        let explicit_foreign = foreign_profile();
        let explicit_sid = OwnedSid::of(explicit_foreign.sid());
        let opened = open_object(&outside.join("secret.txt")).unwrap();
        set_ace(
            opened.handle.as_raw_handle() as HANDLE,
            explicit_sid.ptr(),
            SET_ACCESS,
            READ_EXECUTE,
            false,
        )
        .unwrap();
        drop(opened);
        let before = descriptor_bytes(&outside.join("secret.txt"));
        assert!(file_names(&outside.join("secret.txt"), inherited_sid.ptr()));
        assert!(file_names(&outside.join("secret.txt"), explicit_sid.ptr()));

        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        assert!(
            !file_names(&outside.join("secret.txt"), sid.ptr()),
            "the shared inode must not receive the ACE"
        );
        assert_eq!(
            before,
            descriptor_bytes(&outside.join("secret.txt")),
            "granting left the whole outside DACL unchanged"
        );
        let (_, stdout, stderr) = run(
            &sandbox,
            &cmd(),
            &cmd_args(&format!("type \"{}\"", plain(&workspace.join("hard.txt")))),
            &workspace,
        );
        assert!(
            format!("{stdout}{stderr}").contains(DENIED),
            "{stdout}{stderr}"
        );
        assert_eq!(
            before,
            descriptor_bytes(&outside.join("secret.txt")),
            "the child left the whole outside DACL unchanged"
        );
        assert!(sandbox.close().is_empty());
        assert_eq!(
            before,
            descriptor_bytes(&outside.join("secret.txt")),
            "cleanup left the whole outside DACL unchanged"
        );
        assert!(
            file_names(&outside.join("secret.txt"), inherited_sid.ptr()),
            "the inherited foreign ACE survived"
        );
        assert!(
            file_names(&outside.join("secret.txt"), explicit_sid.ptr()),
            "the explicit foreign ACE survived"
        );
        assert_eq!(
            std::fs::read_to_string(outside.join("secret.txt")).unwrap(),
            "secret"
        );
        drop(inherited_foreign);
        drop(explicit_foreign);
    }

    #[test]
    fn an_ordinary_junction_is_skipped_and_its_target_stays_unreadable() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let outside = fixture_dir(&fixture.path().join("outside"));
        std::fs::write(outside.join("secret.txt"), "secret").unwrap();
        std::fs::write(workspace.join("inside.txt"), "inside").unwrap();
        let status = std::process::Command::new(cmd())
            .args(["/d", "/c", "mklink", "/J"])
            .arg(workspace.join("link"))
            .arg(&outside)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(
            status.success(),
            "the junction is created without admin rights"
        );

        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        assert!(!file_names(&outside.join("secret.txt"), sid.ptr()));
        let (_, stdout, stderr) = run(
            &sandbox,
            &cmd(),
            &cmd_args(&format!(
                "type \"{}\" & type \"{}\"",
                workspace.join("inside.txt").display(),
                workspace.join("link").join("secret.txt").display()
            )),
            &workspace,
        );
        assert!(stdout.contains("inside"), "{stdout}{stderr}");
        assert!(!stdout.contains("secret"), "{stdout}{stderr}");
        assert!(
            format!("{stdout}{stderr}").contains(DENIED),
            "{stdout}{stderr}"
        );
        let root_before = descriptor_bytes(&outside);
        assert!(sandbox.close().is_empty());
        assert_eq!(
            root_before,
            descriptor_bytes(&outside),
            "the junction target is untouched"
        );
    }

    #[test]
    fn a_granted_directory_replaced_by_a_junction_is_cleaned_as_a_link_only() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let outside = fixture_dir(&fixture.path().join("outside"));
        std::fs::write(outside.join("secret.txt"), "secret").unwrap();
        let granted = fixture_dir(&workspace.join("dir"));
        std::fs::write(granted.join("keep.txt"), "keep").unwrap();
        let outside_before = descriptor_bytes(&outside);
        let secret_before = descriptor_bytes(&outside.join("secret.txt"));

        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        assert!(file_names(&granted, sid.ptr()));
        let granted_record = record_of(&open_object(&granted).unwrap());

        // The same object becomes a junction: a directory must be empty for that.
        std::fs::remove_file(granted.join("keep.txt")).unwrap();
        set_mount_point(&granted, &outside).unwrap();
        let opened = open_object(&granted).unwrap();
        assert!(opened.reparse, "the granted directory is now a junction");
        assert_eq!(
            record_of(&opened),
            granted_record,
            "the junction kept the granted directory's identity"
        );

        let errors = sandbox.close();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(
            !file_names(&granted, sid.ptr()),
            "the link object itself is cleaned"
        );
        assert_eq!(
            outside_before,
            descriptor_bytes(&outside),
            "the junction target directory is untouched"
        );
        assert_eq!(
            secret_before,
            descriptor_bytes(&outside.join("secret.txt")),
            "the junction target file is untouched"
        );
    }

    #[test]
    fn a_root_replaced_after_approval_is_refused_before_anything_is_written() {
        let fixture = tempfile::tempdir().unwrap();
        let outside = fixture_dir(&fixture.path().join("outside"));
        std::fs::write(outside.join("secret.txt"), "secret").unwrap();
        let workspace = fixture.path().join("ws");
        let approved = fixture_dir(&workspace);

        std::fs::rename(&workspace, fixture.path().join("moved")).unwrap();
        std::process::Command::new(cmd())
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&workspace)
            .arg(&outside)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();

        let mut sandbox = Sandbox::new().unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        let error = sandbox
            .grant_read_write(&approved, &AtomicBool::new(false))
            .unwrap_err();
        assert!(error.contains("changed after approval"), "{error}");
        assert!(!file_names(&outside.join("secret.txt"), sid.ptr()));
        assert!(sandbox.close().is_empty());
    }

    #[test]
    fn an_ancestor_swapped_for_a_junction_during_the_walk_refuses_the_grant() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let outside = fixture_dir(&fixture.path().join("outside"));
        std::fs::write(outside.join("child.txt"), "secret").unwrap();
        let middle = fixture_dir(&workspace.join("mid"));
        std::fs::write(middle.join("child.txt"), "inside").unwrap();
        let outside_before = descriptor_bytes(&outside);
        let secret_before = descriptor_bytes(&outside.join("child.txt"));
        let moved = workspace.join("mid-moved");

        let mut sandbox = Sandbox::new().unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        // The walk is already enumerating `mid`'s children when the hook fires: the ancestor is
        // replaced between opening it and opening its child.
        let target = middle.join("child.txt");
        let swap_from = middle.clone();
        let swap_to = outside.clone();
        let swap_moved = moved.clone();
        arm_before_open(&target, move |_| {
            std::fs::rename(&swap_from, &swap_moved).expect("the granted child moves aside");
            let status = std::process::Command::new(cmd())
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&swap_from)
                .arg(&swap_to)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("mklink runs");
            assert!(
                status.success(),
                "the junction replaces the moved directory"
            );
        });

        let error = sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap_err();
        assert!(error.contains("resolves to"), "{error}");
        assert!(
            !file_names(&outside.join("child.txt"), sid.ptr()),
            "the outside object is never granted"
        );
        assert_eq!(
            secret_before,
            descriptor_bytes(&outside.join("child.txt")),
            "the outside file's entire DACL is unchanged"
        );
        assert_eq!(
            outside_before,
            descriptor_bytes(&outside),
            "the outside directory's entire DACL is unchanged"
        );
        let errors = sandbox.close();
        assert!(errors.is_empty(), "{errors:?}");
        // The rollback took back the entries the walk wrote before the swap.
        assert!(!file_names(&workspace, sid.ptr()));
        assert!(!file_names(&moved.join("child.txt"), sid.ptr()));
    }

    #[test]
    fn cleanup_survives_a_rename_and_never_touches_a_replacement() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        std::fs::write(workspace.join("data.txt"), "data").unwrap();
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        assert!(file_names(&workspace.join("data.txt"), sid.ptr()));

        // The command (or anything else) moves the tree and puts another directory in its place.
        let moved = fixture.path().join("moved");
        std::fs::rename(&workspace, &moved).unwrap_or_else(|error| {
            panic!("rename the granted root: {error}");
        });
        std::fs::create_dir(&workspace).unwrap();
        std::fs::write(workspace.join("data.txt"), "replacement").unwrap();

        assert!(sandbox.close().is_empty());
        assert!(
            !file_names(&moved.join("data.txt"), sid.ptr()),
            "the original object is cleaned through its recorded identity"
        );
        assert!(
            !file_names(&workspace.join("data.txt"), sid.ptr()),
            "the replacement was never touched"
        );
    }

    #[test]
    fn a_later_grant_failure_rolls_back_the_earlier_grants_immediately() {
        let fixture = tempfile::tempdir().unwrap();
        let first = fixture_dir(&fixture.path().join("first"));
        std::fs::write(first.join("a.txt"), "a").unwrap();
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&first, &AtomicBool::new(false))
            .unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        assert!(file_names(&first.join("a.txt"), sid.ptr()));
        let error = sandbox
            .grant_read_write(&fixture.path().join("missing"), &AtomicBool::new(false))
            .unwrap_err();
        assert!(!error.is_empty());
        assert!(
            !file_names(&first.join("a.txt"), sid.ptr()),
            "the earlier grant was revoked by the failed grant, not left for close"
        );
        assert!(sandbox.close().is_empty());
    }

    #[test]
    fn a_cancelled_grant_writes_nothing_even_for_an_empty_root() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let mut sandbox = Sandbox::new().unwrap();
        let sid = OwnedSid::of(sandbox.sid());
        let error = sandbox
            .grant_read_write(&workspace, &AtomicBool::new(true))
            .unwrap_err();
        assert!(error.contains("cancelled"), "{error}");
        assert!(!file_names(&workspace, sid.ptr()));
        assert!(sandbox.close().is_empty());
    }

    #[test]
    fn two_sandboxes_granting_the_same_tree_keep_each_others_entries() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        std::fs::write(workspace.join("data.txt"), "data").unwrap();
        let unrelated = foreign_profile();
        let unrelated_sid = OwnedSid::of(unrelated.sid());
        inheritable_ace(&workspace.join("data.txt"), unrelated_sid.ptr());

        let first = Sandbox::new().unwrap();
        let second = Sandbox::new().unwrap();
        let first_sid = OwnedSid::of(first.sid());
        let second_sid = OwnedSid::of(second.sid());
        let granted = |mut sandbox: Sandbox| {
            let path = workspace.clone();
            std::thread::spawn(move || {
                sandbox
                    .grant_read_write(&path, &AtomicBool::new(false))
                    .map(|_| sandbox)
            })
        };
        let one = granted(first).join().expect("the first grant runs");
        let two = granted(second).join().expect("the second grant runs");
        let (mut one, mut two) = (one.expect("first grant"), two.expect("second grant"));

        let file = workspace.join("data.txt");
        assert!(file_names(&file, first_sid.ptr()));
        assert!(file_names(&file, second_sid.ptr()));
        assert!(file_names(&file, unrelated_sid.ptr()));

        assert!(one.close().is_empty());
        assert!(
            !file_names(&file, first_sid.ptr()),
            "the first cleanup removed only its own entry"
        );
        assert!(
            file_names(&file, second_sid.ptr()),
            "the second sandbox's entry survived the first cleanup"
        );
        assert!(
            file_names(&file, unrelated_sid.ptr()),
            "the unrelated entry survived the first cleanup"
        );

        assert!(two.close().is_empty());
        assert!(!file_names(&file, second_sid.ptr()));
        assert!(
            file_names(&file, unrelated_sid.ptr()),
            "the unrelated entry survived every cleanup"
        );

        let opened = open_object(&file).unwrap();
        revoke_sid(opened.handle.as_raw_handle() as HANDLE, unrelated_sid.ptr()).unwrap();
        drop(opened);
        drop(unrelated);
    }

    /// The capability SIDs the token of a running process holds.
    fn token_capabilities(process: HANDLE) -> Vec<String> {
        use windows_sys::Win32::Security::{
            GetTokenInformation, TokenCapabilities, TOKEN_GROUPS, TOKEN_QUERY,
        };
        use windows_sys::Win32::System::Threading::OpenProcessToken;
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: the process handle is open for the duration of the call.
        let opened = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) };
        assert_ne!(opened, 0, "{}", io::Error::last_os_error());
        let mut length = 0u32;
        // SAFETY: a size query without a buffer.
        unsafe {
            GetTokenInformation(
                token,
                TokenCapabilities,
                std::ptr::null_mut(),
                0,
                &mut length,
            )
        };
        let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
        // SAFETY: an aligned buffer of the size the query reported.
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenCapabilities,
                buffer.as_mut_ptr() as *mut c_void,
                length,
                &mut length,
            )
        };
        let error = io::Error::last_os_error();
        // SAFETY: opened above.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(token) };
        assert_ne!(ok, 0, "{error}");
        let groups = buffer.as_ptr() as *const TOKEN_GROUPS;
        // SAFETY: the call filled a TOKEN_GROUPS with `GroupCount` entries.
        unsafe {
            let first = (*groups).Groups.as_ptr();
            (0..(*groups).GroupCount as usize)
                .map(|index| sid_string((*first.add(index)).Sid))
                .collect()
        }
    }

    /// `CreateProcessW` gives the token only the capabilities the launch names, not the ones the
    /// profile lists. Before the launch named `internetClient`, a command whose card allowed the
    /// network was still denied it. No command holds a capability its approval did not add.
    #[test]
    fn the_child_token_holds_internet_client_only_when_the_network_is_allowed() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let internet = sid_string(
            Capability::derive(INTERNET_CAPABILITY)
                .unwrap()
                .attributes()
                .Sid,
        );
        for (network, expected) in [(false, Vec::new()), (true, vec![internet])] {
            let mut sandbox = Sandbox::new_with_network(network).unwrap();
            sandbox
                .grant_read_write(&workspace, &AtomicBool::new(false))
                .unwrap();
            let child = sandbox
                .launch(
                    OsStr::new(&powershell()),
                    &powershell_args("Start-Sleep -Seconds 30"),
                    false,
                    &environment(),
                    Some(&workspace),
                )
                .expect("the sandboxed process starts");
            let held = token_capabilities(child.process.as_raw_handle() as HANDLE);
            child.kill.kill_tree_force();
            child.kill.mark_exited();
            let _ = child.wait_exit_code(5_000);
            assert!(sandbox.close().is_empty());
            assert_eq!(held, expected, "network {network}");
        }
    }

    /// The Settings switch that turns the sandbox off: the child keeps the user's own token, so it
    /// reads a folder no grant names, still under its kill-on-close job, and nothing is granted or
    /// cleaned.
    #[test]
    fn an_unconfined_child_has_the_users_token_and_no_grants() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let outside = fixture_dir(&fixture.path().join("outside"));
        std::fs::write(outside.join("note.txt"), "outside-ok").unwrap();
        let mut sandbox = Sandbox::unconfined();
        assert!(!sandbox.contained());
        assert!(sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .is_err());
        let child = sandbox
            .launch(
                OsStr::new(&powershell()),
                &powershell_args("Start-Sleep -Seconds 30"),
                false,
                &environment(),
                Some(&workspace),
            )
            .expect("the process starts");
        let contained = process_token_is_app_container(child.process.as_raw_handle() as HANDLE);
        child.kill.kill_tree_force();
        child.kill.mark_exited();
        let _ = child.wait_exit_code(5_000);
        assert!(!contained.unwrap(), "no AppContainer token");
        let script = format!(
            "Get-Content -LiteralPath '{}'",
            outside.join("note.txt").display()
        );
        let (code, stdout, stderr) = run(
            &sandbox,
            &powershell(),
            &powershell_args(&script),
            &workspace,
        );
        assert_eq!(code, 0, "{stderr}");
        assert!(stdout.contains("outside-ok"), "{stdout}{stderr}");
        assert!(sandbox.close().is_empty());
    }

    #[test]
    fn the_child_and_its_descendant_carry_an_app_container_token() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();

        // `ShellExecute` is not available in a container; .NET with `UseShellExecute = false`
        // starts the child through CreateProcess, which is. The child sleeps, so the job has
        // something to kill.
        let pid_file = workspace.join("pid.txt");
        let child_args = format!(
            "-NoLogo -NoProfile -NonInteractive -EncodedCommand {}",
            encoded("Start-Sleep -Seconds 60")
        );
        let script = format!(
            "$psi = New-Object System.Diagnostics.ProcessStartInfo; \
             $psi.FileName = '{program}'; $psi.Arguments = '{arguments}'; \
             $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true; \
             $p = [System.Diagnostics.Process]::Start($psi); \
             Set-Content -LiteralPath '{pid}' -Value $p.Id -NoNewline; \
             Start-Sleep -Seconds 30",
            program = powershell().replace('\'', "''"),
            arguments = child_args.replace('\'', "''"),
            pid = pid_file.display()
        );
        let mut child = sandbox
            .launch(
                OsStr::new(&powershell()),
                &powershell_args(&script),
                false,
                &environment(),
                Some(&workspace),
            )
            .expect("the root process starts");
        let mut stdout = child.take_stdout().expect("stdout");
        let mut stderr = child.take_stderr().expect("stderr");
        let out = std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stdout.read_to_end(&mut buffer);
            String::from_utf8_lossy(&buffer).into_owned()
        });
        let err = std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stderr.read_to_end(&mut buffer);
            String::from_utf8_lossy(&buffer).into_owned()
        });

        // A pid is only read once the file holds a complete, parseable number: `Set-Content`
        // creates the file before it writes.
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut failure = None;
        let descendant = loop {
            if let Ok(text) = std::fs::read_to_string(&pid_file) {
                if let Ok(pid) = text.trim().parse::<u32>() {
                    if pid != 0 {
                        break Some(pid);
                    }
                }
            }
            if let Some(code) = child.try_exit_code().expect("exit code") {
                failure = Some(format!("the root exited early with {code}"));
                break None;
            }
            if Instant::now() >= deadline {
                failure = Some("the descendant never reported a complete pid".into());
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };

        // Both the direct child (through its process handle) and the descendant (through a fresh
        // query open) must carry `TokenIsAppContainer`.
        let descendant = match descendant {
            Some(pid) => {
                if !process_token_is_app_container(child.process.as_raw_handle() as HANDLE)
                    .unwrap_or(false)
                {
                    failure = Some("the direct child is not an AppContainer".into());
                } else if !pid_token_is_app_container(pid) {
                    failure = Some("the descendant did not inherit the AppContainer token".into());
                } else if !crate::cli::process_tree::pid_alive(pid) {
                    failure = Some("the descendant was gone before it could be checked".into());
                }
                Some(pid)
            }
            None => None,
        };

        if failure.is_none() {
            if let Some(pid) = descendant {
                // The container cannot take this process down.
                let parent = std::process::id();
                let (code, stdout, stderr) = run(
                    &sandbox,
                    &cmd(),
                    &cmd_args(&format!("taskkill /pid {parent} /f")),
                    &workspace,
                );
                assert_ne!(code, 0, "{stdout}{stderr}");
                assert!(
                    format!("{stdout}{stderr}")
                        .to_lowercase()
                        .contains("denied")
                        || !stdout.contains("SUCCESS"),
                    "{stdout}{stderr}"
                );

                // Killing the job ends the root and its descendant.
                child.kill.kill_tree_force();
                let _ = child.wait_exit_code(10_000);
                child.kill.mark_exited();
                let deadline = Instant::now() + Duration::from_secs(10);
                while crate::cli::process_tree::pid_alive(pid) {
                    assert!(Instant::now() < deadline, "the descendant survived the job");
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
        child.kill.kill_tree_force();
        let _ = child.wait_exit_code(10_000);
        child.kill.mark_exited();
        let output = format!(
            "{}{}",
            out.join().unwrap_or_default(),
            err.join().unwrap_or_default()
        );
        if let Some(message) = failure {
            panic!("{message}; output: {output}");
        }
        assert!(sandbox.close().is_empty());
    }

    #[test]
    fn loopback_network_is_denied_with_a_positive_control() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let script = format!(
            "Write-Output 'START'; $c = New-Object Net.Sockets.TcpClient; try {{ $c.Connect('127.0.0.1', {port}); Write-Output 'CONNECTED' }} catch {{ Write-Output \"DENIED: $($_.Exception.Message)\" }}"
        );

        // Positive control: the very same script outside the sandbox reaches the listener.
        let control = std::process::Command::new(powershell())
            .args(powershell_args(&script))
            .output()
            .unwrap();
        let control = String::from_utf8_lossy(&control.stdout).into_owned();
        assert!(control.contains("CONNECTED"), "{control}");

        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        let (_, stdout, stderr) = run(
            &sandbox,
            &powershell(),
            &powershell_args(&script),
            &workspace,
        );
        assert!(
            stdout.contains("START"),
            "PowerShell runs in the container: {stdout}{stderr}"
        );
        assert!(
            stdout.contains("DENIED"),
            "loopback must be denied: {stdout}{stderr}"
        );
        assert!(!stdout.contains("CONNECTED"), "{stdout}");
        assert!(sandbox.close().is_empty());
        drop(listener);
    }

    #[test]
    fn stdin_is_end_of_file_and_stdout_is_captured() {
        let fixture = tempfile::tempdir().unwrap();
        let workspace = fixture_dir(&fixture.path().join("ws"));
        let mut sandbox = Sandbox::new().unwrap();
        sandbox
            .grant_read_write(&workspace, &AtomicBool::new(false))
            .unwrap();
        // `more` copies stdin to stdout; with a NUL device it must reach end of file and end.
        let (_, stdout, _) = run_with_limit(
            &sandbox,
            &cmd(),
            &cmd_args("more & echo done"),
            &workspace,
            Duration::from_secs(15),
        );
        assert!(stdout.contains("done"), "{stdout}");
        assert!(sandbox.close().is_empty());
    }

    #[test]
    fn the_profile_storage_of_the_command_is_removed_with_the_profile_and_nothing_else_is() {
        let fixture = tempfile::tempdir().unwrap();
        let fixture_file = fixture.path().join("fixture.txt");
        std::fs::write(&fixture_file, "kept").unwrap();
        let mut sandbox = Sandbox::new().unwrap();

        // The container's own TEMP is its profile storage; Windows creates and own it, not us.
        let (code, stdout, stderr) = run(
            &sandbox,
            &cmd(),
            &cmd_args("echo %TEMP% & echo owned>\"%TEMP%\\owned.txt\""),
            &fixture.path().canonicalize().unwrap(),
        );
        assert_eq!(code, 0, "{stdout}{stderr}");
        let temp = stdout
            .lines()
            .next()
            .expect("the child printed its TEMP")
            .trim()
            .to_owned();
        assert!(
            temp.contains("ai-bridge.sandbox."),
            "the child's TEMP is its profile storage: {temp}"
        );
        assert!(
            std::path::Path::new(&temp).join("owned.txt").exists(),
            "the child wrote into its profile storage"
        );

        assert!(sandbox.close().is_empty());
        assert!(
            !std::path::Path::new(&temp).exists(),
            "the profile removal took the container's own storage with it"
        );
        assert_eq!(
            std::fs::read_to_string(&fixture_file).unwrap(),
            "kept",
            "the fixture outside the profile storage is untouched"
        );
    }

    #[test]
    fn a_case_differing_sibling_is_not_inside_the_granted_root() {
        let prefix = format!("{}\\", r"\\?\C:\work\Foo");
        assert!(path_is_under(r"\\?\C:\work\Foo\child.txt", &prefix));
        assert!(
            !path_is_under(r"\\?\C:\work\foo\child.txt", &prefix),
            "a case-sensitive sibling directory is a different scope"
        );
    }

    #[test]
    fn command_lines_quote_arguments_and_keep_the_cmd_script_verbatim() {
        let line = command_line(
            OsStr::new(r"C:\Windows\System32\cmd.exe"),
            &["/d".into(), "/c".into(), "echo \"a b\"".into()],
            true,
        );
        assert_eq!(
            String::from_utf16_lossy(&line[..line.len() - 1]),
            r#"C:\Windows\System32\cmd.exe /d /c echo "a b""#
        );
        let line = command_line(OsStr::new("prog"), &["a b".into()], false);
        assert_eq!(
            String::from_utf16_lossy(&line[..line.len() - 1]),
            r#"prog "a b""#
        );
    }

    #[test]
    fn a_command_line_at_the_windows_limit_is_accepted_and_beyond_it_is_refused() {
        let at_limit = wide(OsStr::new(&"x".repeat(32_766)));
        assert_eq!(at_limit.len(), 32_767);
        assert!(checked_command_line(&at_limit).is_ok());
        let beyond = wide(OsStr::new(&"x".repeat(32_767)));
        let error = checked_command_line(&beyond).unwrap_err();
        assert!(error.contains("32767"), "{error}");
        assert!(error.contains("not started"), "{error}");
    }

    #[test]
    fn an_empty_environment_block_is_two_nul_terminators() {
        assert_eq!(environment_block(&Env::new()), vec![0u16, 0u16]);
        assert_eq!(
            environment_block(&Env::new().with("A", "1")),
            vec![u16::from(b'A'), u16::from(b'='), u16::from(b'1'), 0, 0]
        );
    }

    #[test]
    fn a_working_directory_is_normalized_for_the_shell_or_refused() {
        let drive = shell_cwd(Path::new(r"\\?\C:\work\project"), false).unwrap();
        assert_eq!(drive, std::ffi::OsString::from(r"C:\work\project"));
        let unc = shell_cwd(Path::new(r"\\?\UNC\server\share\project"), false).unwrap();
        assert_eq!(unc, std::ffi::OsString::from(r"\\server\share\project"));
        let plain = shell_cwd(Path::new(r"C:\work"), true).unwrap();
        assert_eq!(plain, std::ffi::OsString::from(r"C:\work"));
        // cmd silently uses another working directory on a UNC share, so it is refused for it.
        let unc_cmd = shell_cwd(Path::new(r"\\server\share\project"), true).unwrap_err();
        assert!(unc_cmd.to_string().contains("UNC"));
        let volume = shell_cwd(
            Path::new(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\"),
            true,
        )
        .unwrap_err();
        assert!(volume.to_string().contains("no shell-compatible form"));
    }
}
