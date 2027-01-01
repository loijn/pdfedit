/* Paper per-user installer/uninstaller. No elevation, network access, downloaded
 * scripts, policy edits or security bypasses. All payload bytes are PE resources. */
#define UNICODE 1
#define _UNICODE 1
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shlobj.h>
#include <shellapi.h>
#include <string.h>
#include <shobjidl.h>
#include <strsafe.h>
#include <wchar.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <uxtheme.h>

#define N 4096
#define VERSION L"0.17.2"
#define REGKEY L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Paper.DocumentWorkbench"
#define MARKER "Paper.DocumentWorkbench.Installation.1\n"
static const wchar_t *files[] = {L"paper.exe", L"paper-cli.exe", L"README.md", L"LICENSE", L"third-party-notices.zip", L".paper-owner"};
static wchar_t local[N], programs[N], app[N], settings[N], shortcut[N], desktop_shortcut[N], uninstall_exe[N], executable[N];
static int join(wchar_t *dest, const wchar_t *base, const wchar_t *leaf) {
    return SUCCEEDED(StringCchPrintfW(dest,N,L"%ls\\%ls",base,leaf));
}
static int known(REFKNOWNFOLDERID id, wchar_t *dest) {
    PWSTR value = NULL;
    HRESULT hr = SHGetKnownFolderPath(id, KF_FLAG_CREATE, NULL, &value);
    if (FAILED(hr)) return 0;
    int ok = SUCCEEDED(StringCchCopyW(dest,N,value));
    CoTaskMemFree(value);
    return ok;
}
static int dir_ok(const wchar_t *path) {
    DWORD a = GetFileAttributesW(path);
    return a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY) && !(a & FILE_ATTRIBUTE_REPARSE_POINT);
}
static int ensure_dir(const wchar_t *p) {
    return CreateDirectoryW(p,NULL) || (GetLastError()==ERROR_ALREADY_EXISTS && dir_ok(p));
}
static int exists(const wchar_t *p) { return GetFileAttributesW(p)!=INVALID_FILE_ATTRIBUTES; }
static void msg(const wchar_t *s, UINT flags) { MessageBoxW(NULL,s,L"Paper Setup",flags|MB_SETFOREGROUND); }
/* Worker-to-UI messages carry only immutable string literals. */
#define WM_SETUP_PROGRESS (WM_APP+11)
#define WM_SETUP_DONE (WM_APP+12)
static HWND wizard;
static const wchar_t *failure_text = NULL;
static const wchar_t *warning_text = NULL;
static int want_desktop = 0;
static void progress(int percent, const wchar_t *status) {
    if (wizard) PostMessageW(wizard, WM_SETUP_PROGRESS, (WPARAM)percent, (LPARAM)status);
}
static int error(const wchar_t *s) { failure_text=s; return 1; }
static int paths(void) {
    wchar_t base[N], start[N], desktop[N];
    if (known(&FOLDERID_Desktop,desktop)) join(desktop_shortcut,desktop,L"Paper.lnk");
    return known(&FOLDERID_LocalAppData,local) && known(&FOLDERID_Programs,start)
      && join(base,local,L"Programs") && join(programs,local,L"Programs")
      && join(app,base,L"Paper") && join(settings,local,L"Paper")
      && join(shortcut,start,L"Paper (PDF Workbench).lnk")
      && join(uninstall_exe,settings,L"paper-uninstall.exe") && join(executable,app,L"paper.exe");
}
static int write_bytes(const wchar_t *dest, const void *bytes, DWORD count) {
    HANDLE file = CreateFileW(dest,GENERIC_WRITE,0,NULL,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,NULL);
    if (file==INVALID_HANDLE_VALUE) return 0;
    DWORD wrote=0;
    int ok=WriteFile(file,bytes,count,&wrote,NULL) && wrote==count && FlushFileBuffers(file);
    CloseHandle(file);
    if (!ok) DeleteFileW(dest);
    return ok;
}
#ifndef PAPER_UNINSTALL
static int unpack(int id,const wchar_t *dest) {
    HRSRC r=FindResourceW(NULL,MAKEINTRESOURCEW(id),RT_RCDATA);
    if(!r) return 0;
    HGLOBAL h=LoadResource(NULL,r);
    if(!h) return 0;
    const void *bytes=LockResource(h);
    DWORD n=SizeofResource(NULL,r);
    return bytes && n && write_bytes(dest,bytes,n);
}
#endif
static int owned(const wchar_t *path) {
    if(!dir_ok(path)) return 0;
    wchar_t marker[N]; if(!join(marker,path,L".paper-owner")) return 0;
    DWORD attr=GetFileAttributesW(marker);
    if(attr==INVALID_FILE_ATTRIBUTES || attr & (FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)) return 0;
    HANDLE h=CreateFileW(marker,GENERIC_READ,FILE_SHARE_READ,NULL,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,NULL);
    if(h==INVALID_HANDLE_VALUE) return 0;
    char data[128]; DWORD got=0;
    int ok=ReadFile(h,data,sizeof(data),&got,NULL) && got==sizeof(MARKER)-1 && !memcmp(data,MARKER,got);
    CloseHandle(h); return ok;
}
static int allowed_files(const wchar_t *path) {
    wchar_t query[N]; if(!join(query,path,L"*")) return 0;
    WIN32_FIND_DATAW item; HANDLE h=FindFirstFileW(query,&item);
    if(h==INVALID_HANDLE_VALUE) return 0;
    int ok=1;
    do {
        if(!wcscmp(item.cFileName,L".") || !wcscmp(item.cFileName,L"..")) continue;
        int found=0;
        for(int i=0;i<6;i++) if(!lstrcmpiW(item.cFileName,files[i])) found=1;
        if(!found || item.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)) {ok=0;break;}
    }while(FindNextFileW(h,&item));
    FindClose(h);return ok;
}
static int files_unlocked(const wchar_t *path) {
    wchar_t p[N];
    for (int i=0;i<6;i++) {
        if(!join(p,path,files[i])) return 0;
        if(!exists(p)) continue;
        HANDLE h=CreateFileW(p,DELETE,0,NULL,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,NULL);
        if(h==INVALID_HANDLE_VALUE) return 0;
        CloseHandle(h);
    }
    return 1;
}
static int remove_files(const wchar_t *path) {
    // Only known installer files; do not recurse or touch user documents.
    wchar_t name[N]; int ok=1;
    for(int i=0;i<5;i++){
        if(!join(name,path,files[i])) return 0;
        if(exists(name) && !DeleteFileW(name)) ok=0;
    }
    if(ok && join(name,path,files[5]) && exists(name) && !DeleteFileW(name)) ok=0;
    if(ok) { RemoveDirectoryW(path); }
    return ok;
}
static int shell_link_matches(const wchar_t *path) {
    if(!path[0]) return 0;
    if(!exists(path)) return 1;
    IShellLinkW *link=NULL; IPersistFile *persist=NULL; wchar_t dest[N]; int ok=0;
    HRESULT hr=CoCreateInstance(&CLSID_ShellLink,NULL,CLSCTX_INPROC_SERVER,&IID_IShellLinkW,(void**)&link);
    if(SUCCEEDED(hr)){
        hr=IShellLinkW_QueryInterface(link,&IID_IPersistFile,(void**)&persist);
        if(SUCCEEDED(hr)){
            hr=IPersistFile_Load(persist,path,STGM_READ);
            if(SUCCEEDED(hr) && SUCCEEDED(IShellLinkW_GetPath(link,dest,N,NULL,SLGP_RAWPATH)))
                ok=!lstrcmpiW(dest,executable);
            IPersistFile_Release(persist);
        }
        IShellLinkW_Release(link);
    }
    return ok;
}
#ifndef PAPER_UNINSTALL
static int make_shortcut(const wchar_t *path) {
    if(!shell_link_matches(path)) return 0;
    IShellLinkW *link=NULL; IPersistFile *persist=NULL; int ok=0;
    HRESULT hr=CoCreateInstance(&CLSID_ShellLink,NULL,CLSCTX_INPROC_SERVER,&IID_IShellLinkW,(void**)&link);
    if(SUCCEEDED(hr)){
        if(SUCCEEDED(IShellLinkW_SetPath(link,executable)) &&
           SUCCEEDED(IShellLinkW_SetWorkingDirectory(link,app)) &&
           SUCCEEDED(IShellLinkW_SetDescription(link,L"Paper — PDF, image and XML workbench")) &&
           SUCCEEDED(IShellLinkW_SetIconLocation(link,executable,0)) &&
           SUCCEEDED(IShellLinkW_QueryInterface(link,&IID_IPersistFile,(void**)&persist))){
            ok=SUCCEEDED(IPersistFile_Save(persist,path,TRUE));
            IPersistFile_Release(persist);
        }
        IShellLinkW_Release(link);
    }
    return ok;
}
static int regstr(HKEY k,const wchar_t *name,const wchar_t *data) {
    return RegSetValueExW(k,name,0,REG_SZ,(const BYTE*)data,(DWORD)((wcslen(data)+1)*sizeof(wchar_t)))==ERROR_SUCCESS;
}
static int regdword(HKEY k,const wchar_t *name,DWORD value) {
    return RegSetValueExW(k,name,0,REG_DWORD,(const BYTE*)&value,sizeof(value))==ERROR_SUCCESS;
}
static int register_uninstall(void) {
    HKEY k; wchar_t command[N];
    if(FAILED(StringCchPrintfW(command,N,L"\"%ls\" --uninstall",uninstall_exe))) return 0;
    if(RegCreateKeyExW(HKEY_CURRENT_USER,REGKEY,0,NULL,REG_OPTION_NON_VOLATILE,KEY_SET_VALUE,NULL,&k,NULL)!=ERROR_SUCCESS) return 0;
    int ok=regstr(k,L"DisplayName",L"Paper") && regstr(k,L"DisplayVersion",VERSION)
      && regstr(k,L"InstallLocation",app) && regstr(k,L"DisplayIcon",executable)
      && regstr(k,L"UninstallString",command) && regdword(k,L"NoModify",1) && regdword(k,L"NoRepair",1)
      && regdword(k,L"EstimatedSize",20480);
    RegCloseKey(k);
    return ok;
}
static int install(void) {
    progress(5,L"Checking installation folders…");
    if(!ensure_dir(programs)||!ensure_dir(settings)) return error(L"Could not create the per-user installation directories.");
    int upgrading=exists(app);
    if(upgrading && (!owned(app)||!allowed_files(app))) return error(L"The destination already contains a different or modified folder. Move any personal files out of that folder before installing. Nothing was overwritten.");
    if(upgrading && !files_unlocked(app)) return error(L"Close Paper and its command-line client, then run Setup again.");
    if(exists(uninstall_exe)) {
        // A retained uninstaller can exist following removal. Only replace the
        // exact installer-owned filename in the Paper preferences directory.
        DWORD attr=GetFileAttributesW(uninstall_exe);
        if(attr & (FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)) return error(L"The uninstaller path is not a regular file.");
    }
    wchar_t stage[N], backup[N], stub[N], dest[N];
    StringCchPrintfW(stage,N,L"%ls\\Paper.install-%lu",programs,GetCurrentProcessId());
    StringCchPrintfW(backup,N,L"%ls\\Paper.backup-%lu",programs,GetCurrentProcessId());
    StringCchPrintfW(stub,N,L"%ls\\paper-uninstall-%lu.tmp",settings,GetCurrentProcessId());
    if(!CreateDirectoryW(stage,NULL)) return error(L"Could not create a temporary installation directory.");
    int ok=1;
    for(int i=0;i<5 && ok;i++) {
        static const wchar_t *labels[]={L"Installing Paper…",L"Installing command-line tools…",L"Writing documentation…",L"Writing license…",L"Writing third-party notices…"};
        progress(12+i*11,labels[i]);
        ok=join(dest,stage,files[i]) && unpack(101+i,dest);
    }
    progress(69,L"Preparing the uninstaller…");
    ok=ok && join(dest,stage,files[5]) && write_bytes(dest,MARKER,sizeof(MARKER)-1) && unpack(106,stub);
    if(!ok){remove_files(stage);DeleteFileW(stub);return error(L"Could not extract the installation files. The previous installation was not changed.");}
    progress(78,L"Finalizing application files…");
    if(upgrading && !MoveFileExW(app,backup,MOVEFILE_WRITE_THROUGH)){
        remove_files(stage);DeleteFileW(stub);return error(L"Could not replace the previous installation. Close Paper and try again.");
    }
    if(!MoveFileExW(stage,app,MOVEFILE_WRITE_THROUGH)){
        if(upgrading) MoveFileExW(backup,app,MOVEFILE_WRITE_THROUGH);
        remove_files(stage);DeleteFileW(stub);return error(L"Could not complete the installation. The old folder was restored if possible.");
    }
    if(!MoveFileExW(stub,uninstall_exe,MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH)){
        remove_files(app);if(upgrading)MoveFileExW(backup,app,MOVEFILE_WRITE_THROUGH);
        DeleteFileW(stub);return error(L"Could not install the uninstaller. The old folder was restored if possible.");
    }
    if(upgrading && !remove_files(backup)) warning_text=L"Paper installed. An old backup folder could not be removed.";
    progress(90,L"Registering Paper with Windows…");
    int registered=register_uninstall();
    int linked=make_shortcut(shortcut);
    int desktop_ok=1;
    if (want_desktop) desktop_ok=make_shortcut(desktop_shortcut);
    else if (desktop_shortcut[0] && exists(desktop_shortcut) && shell_link_matches(desktop_shortcut))
        desktop_ok=DeleteFileW(desktop_shortcut);
    if(!registered || !linked || !desktop_ok)
        warning_text=L"Paper installed, but one or more Windows shortcuts or the Installed apps entry could not be created. You can still open Paper from its installation folder.";
    progress(100,L"Installation complete");
    return 0;
}
#else
static int uninstall(void) {
    if(!owned(app)) return error(L"No installer-owned Paper installation was found. No files were removed.");
    progress(12,L"Checking installation…");
    if(!files_unlocked(app)) return error(L"Close Paper and its command-line client before uninstalling.");
    progress(40,L"Removing application files…");
    if(!remove_files(app)) return error(L"Some installation files could not be removed. Close Paper and run the uninstaller again.");
    progress(82,L"Removing Windows shortcuts…");
    if(shell_link_matches(shortcut)) DeleteFileW(shortcut);
    if(desktop_shortcut[0] && shell_link_matches(desktop_shortcut)) DeleteFileW(desktop_shortcut);
    if(RegDeleteTreeW(HKEY_CURRENT_USER,REGKEY)!=ERROR_SUCCESS)
        warning_text=L"Paper was removed, but Windows could not remove its Installed apps entry.";
    progress(100,L"Removal complete");
    return 0;
}
#endif
#include "setup_ui.h"

int WINAPI wWinMain(HINSTANCE instance,HINSTANCE previous,PWSTR args,int show){
    (void)previous;(void)args;(void)show;
    HRESULT com=CoInitializeEx(NULL,COINIT_APARTMENTTHREADED);
    if(!paths()){if(SUCCEEDED(com))CoUninitialize();msg(L"Windows could not locate the current user's folders.",MB_OK|MB_ICONERROR);return 1;}
    HANDLE lock=CreateMutexW(NULL,TRUE,L"Local\\Paper.DocumentWorkbench.Setup");
    if(!lock || GetLastError()==ERROR_ALREADY_EXISTS){
        if(lock)CloseHandle(lock);
        msg(L"Paper Setup or removal is already running.",MB_OK|MB_ICONINFORMATION);
        if(SUCCEEDED(com))CoUninitialize();
        return 1;
    }
    int result=run_wizard(instance);
    ReleaseMutex(lock);CloseHandle(lock);
    if(SUCCEEDED(com))CoUninitialize();
    return result;
}
