// Native private-beta launcher. No shell, elevation, startup registration or reader activation.
#include <windows.h>
#include <shlobj.h>
#include <string>
#include <vector>

namespace {
constexpr wchar_t kMutex[] = L"Local\\AllAloud.PrivateBeta.SetupOrSession.v1";
struct Handle {
    HANDLE value = nullptr;
    ~Handle() { if (value && value != INVALID_HANDLE_VALUE) CloseHandle(value); }
    Handle() = default;
    explicit Handle(HANDLE v) : value(v) {}
    Handle(const Handle&) = delete;
    Handle& operator=(const Handle&) = delete;
};
int error(const wchar_t* message) {
    MessageBoxW(nullptr, message, L"AllAloud Private Beta", MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
    return 1;
}
bool ordinaryDirectory(const std::wstring& p) {
    DWORD a = GetFileAttributesW(p.c_str());
    return a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY) && !(a & FILE_ATTRIBUTE_REPARSE_POINT);
}
bool ordinaryFile(const std::wstring& p) {
    DWORD a = GetFileAttributesW(p.c_str());
    return a != INVALID_FILE_ATTRIBUTES && !(a & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT));
}
// Rust fs::canonicalize on Windows returns the extended DOS path. The
// admitted runtime intentionally requires that exact canonical parent.
std::wstring canonicalDirectory(const std::wstring& path) {
    Handle directory(CreateFileW(path.c_str(), FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, nullptr));
    BY_HANDLE_FILE_INFORMATION info{};
    if (directory.value == INVALID_HANDLE_VALUE ||
        !GetFileInformationByHandle(directory.value, &info) ||
        !(info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) ||
        (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT)) return {};
    std::vector<wchar_t> finalPath(32768);
    const DWORD length = GetFinalPathNameByHandleW(directory.value, finalPath.data(),
        static_cast<DWORD>(finalPath.size()), FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    if (!length || length >= finalPath.size()) return {};
    return std::wstring(finalPath.data(), length);
}
std::wstring quote(const std::wstring& path) { return L"\"" + path + L"\""; }
}
int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR, int) {
    Handle mutex(CreateMutexW(nullptr, FALSE, kMutex));
    DWORD mutexError = GetLastError();
    if (!mutex.value || mutexError == ERROR_ALREADY_EXISTS)
        return error(L"AllAloud Private Beta is already open, or Setup is running. Stop and close it first.");
    std::vector<wchar_t> module(32768);
    DWORD n = GetModuleFileNameW(nullptr, module.data(), static_cast<DWORD>(module.size()));
    if (!n || n >= module.size()) return error(L"Cannot locate installed AllAloud. Reinstall the beta.");
    std::wstring folder(module.data(), n);
    auto slash = folder.find_last_of(L"\\/");
    if (slash == std::wstring::npos) return error(L"Invalid installation location.");
    folder.resize(slash);
    std::wstring reader = folder + L"\\AllAloud.exe";
    if (!ordinaryFile(reader) || !ordinaryFile(folder + L"\\AllAloudUI.exe"))
        return error(L"AllAloud files are missing. Reinstall the beta.");
    PWSTR local = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_DEFAULT, nullptr, &local)) || !local)
        return error(L"Cannot locate your local application settings.");
    std::wstring parent(local); CoTaskMemFree(local);
    parent += L"\\AllAloud-Private-Beta";
    if (!CreateDirectoryW(parent.c_str(), nullptr) && GetLastError() != ERROR_ALREADY_EXISTS)
        return error(L"Cannot create the isolated beta settings folder.");
    if (!ordinaryDirectory(parent)) return error(L"Refused an unexpected beta settings folder.");
    const std::wstring canonicalParent = canonicalDirectory(parent);
    if (canonicalParent.empty()) return error(L"Cannot resolve the isolated settings folder.");
    std::wstring profile = canonicalParent + L"\\profile";
    const DWORD attrs = GetFileAttributesW(profile.c_str());
    std::wstring flag;
    if (attrs == INVALID_FILE_ATTRIBUTES) {
        const DWORD why = GetLastError();
        if (why != ERROR_FILE_NOT_FOUND && why != ERROR_PATH_NOT_FOUND) return error(L"Cannot check the isolated beta profile.");
        flag = L"--isolated-profile-new";
    } else {
        if (!ordinaryDirectory(profile) || !ordinaryFile(profile + L"\\.allaloud-isolated-preview"))
            return error(L"Refused an unmarked or redirected settings folder. No settings were changed.");
        flag = L"--isolated-profile-reopen";
    }
    // Keep the launcher and child tree bound together, including crash cleanup.
    // No forced termination of a running reader except OS cleanup if launcher dies.
    Handle job(CreateJobObjectW(nullptr, nullptr));
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if (!job.value || !SetInformationJobObject(job.value, JobObjectExtendedLimitInformation, &limits, static_cast<DWORD>(sizeof(limits))))
        return error(L"Cannot establish the beta recovery boundary. AllAloud remains Off.");
    std::wstring command = quote(reader) + L" control-center " + flag + L" " + quote(profile);
    STARTUPINFOW si{}; si.cb = static_cast<DWORD>(sizeof(si));
    PROCESS_INFORMATION pi{};
    if (!CreateProcessW(reader.c_str(), command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW | CREATE_SUSPENDED,
                        nullptr, folder.c_str(), &si, &pi))
        return error(L"Cannot open the AllAloud Control Center. AllAloud remains Off.");
    Handle child(pi.hProcess), thread(pi.hThread);
    if (!AssignProcessToJobObject(job.value, child.value) || ResumeThread(thread.value) == static_cast<DWORD>(-1)) {
        // The child was created suspended and has never been admitted to run.
        TerminateProcess(child.value, 1);
        WaitForSingleObject(child.value, 5000);
        return error(L"Cannot establish safe startup. AllAloud remains Off.");
    }
    if (WaitForSingleObject(child.value, INFINITE) != WAIT_OBJECT_0)
        return error(L"AllAloud Control Center ended unexpectedly.");
    DWORD status = 1;
    if (!GetExitCodeProcess(child.value, &status) || status != 0)
        return error(L"AllAloud Control Center could not finish normally. Reopen it or contact the beta maintainer.");
    return 0;
}
