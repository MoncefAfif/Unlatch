// Unlatch and Revo Free Portable - Windows x64 desktop measurements.
// Build using an x64 MSVC Native Tools shell. See the accompanying method.
// No input data or screenshots are saved. No uninstaller is invoked.
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <evntrace.h>
#include <evntcons.h>
#include <psapi.h>
#include <bcrypt.h>
#include <objbase.h>
#include <array>
#include <thread>
#include <atomic>
#include <string>
#include <algorithm>
#include <vector>
#include <memory>
#include <stdexcept>
#include <cstdio>
#include <io.h>
#include <climits>
#include <timeapi.h>
#pragma comment(lib,"winmm.lib")
#include <cstdarg>
#include <cwctype>
#include <cmath>
#pragma comment(lib,"advapi32.lib")
#pragma comment(lib,"user32.lib")
#pragma comment(lib,"psapi.lib")
#pragma comment(lib,"ole32.lib")
#pragma comment(lib,"bcrypt.lib")

static FILE *output=nullptr;
static long long freq;
static unsigned cpus;
static std::wstring root;
static void logline(const char* fmt,...) {
    va_list args; va_start(args,fmt);
    vfprintf(output,fmt,args);
    va_end(args); fputc('\n',output); fflush(output);
}
static void check(bool ok,const char* m) {if(!ok) throw std::runtime_error(m);}
struct Handle {
    HANDLE h;
    explicit Handle(HANDLE x):h(x){}
    Handle(const Handle&)=delete;
    ~Handle(){if(h && h!=INVALID_HANDLE_VALUE) CloseHandle(h);}
};
static std::wstring unique() {
    GUID g; wchar_t s[48]={};
    check(SUCCEEDED(CoCreateGuid(&g)) && StringFromGUID2(g,s,48)>0,"GUID error");
    return s;
}
static long long qpc(){LARGE_INTEGER t; QueryPerformanceCounter(&t);return t.QuadPart;}
static double ms(long long a,long long b){return 1000.0*(b-a)/freq;}
static void waitUntil(long long start,double when){
    while(ms(start,qpc())<when)Sleep(1);
}
static double cpu(HANDLE process) {
    FILETIME start,end,kernel,user;
    check(GetProcessTimes(process,&start,&end,&kernel,&user)!=0,"process timing");
    auto ticks=[](FILETIME f){return (ULONGLONG(f.dwHighDateTime)<<32)|f.dwLowDateTime;};
    return (ticks(user)+ticks(kernel))/10000.;
}
static ULONGLONG cycles(HANDLE proc){
    ULONGLONG n=0;check(QueryProcessCycleTime(proc,&n)!=0,"process cycles");return n;
}
static void verify(const std::wstring& file,const std::string& expected) {
    Handle f(CreateFileW(file.c_str(),GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,0,nullptr));
    check(f.h!=INVALID_HANDLE_VALUE,"Missing release file");
    BCRYPT_ALG_HANDLE alg;BCRYPT_HASH_HANDLE hash;
    check(BCryptOpenAlgorithmProvider(&alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)==0,"SHA-256");
    check(BCryptCreateHash(alg,&hash,nullptr,0,nullptr,0,0)==0,"SHA-256 init");
    BYTE buf[65536],digest[32];DWORD n;
    do {
        check(ReadFile(f.h,buf,sizeof buf,&n,nullptr)!=0,"file read");
        if(n)check(BCryptHashData(hash,buf,n,0)==0,"hash update");
    }while(n);
    check(BCryptFinishHash(hash,digest,32,0)==0,"hash finalize");
    BCryptDestroyHash(hash);BCryptCloseAlgorithmProvider(alg,0);
    char hex[65];
    for(int i=0;i<32;++i)sprintf_s(hex+2*i,65-2*i,"%02x",digest[i]);
    check(expected==hex,"Unexpected release file hash");
}

struct Window { DWORD pid; bool revo; HWND handle=nullptr; int width=0,height=0; };
static BOOL CALLBACK findWindow(HWND h,LPARAM context) {
    auto& w=*reinterpret_cast<Window*>(context); DWORD pid=0;
    GetWindowThreadProcessId(h,&pid);
    if(pid!=w.pid || !IsWindowVisible(h) || !IsWindowEnabled(h) || IsIconic(h))return TRUE;
    RECT r;wchar_t title[256]={};
    if(!GetClientRect(h,&r)||r.right<480||r.bottom<300||!GetWindowTextW(h,title,256))return TRUE;
    if(w.revo?!wcsstr(title,L"Revo Uninstaller"):!wcsstr(title,L"Unlatch"))return TRUE;
    DWORD_PTR result=0;
    if(!SendMessageTimeoutW(h,WM_NULL,0,0,SMTO_ABORTIFHUNG|SMTO_BLOCK,100,&result)) return TRUE;
    w.handle=h;w.width=r.right;w.height=r.bottom;return FALSE;
}

static bool sendRefresh(Window& w,bool mainOnly) {
    DWORD pid=0;
    DWORD tid=GetWindowThreadProcessId(w.handle,&pid);
    if(!tid||pid!=w.pid)return false;
    GUITHREADINFO gui={sizeof gui};
    HWND target=w.handle;
    if(!mainOnly && GetGUIThreadInfo(tid,&gui) && gui.hwndFocus){
        GetWindowThreadProcessId(gui.hwndFocus,&pid);
        if(pid==w.pid)target=gui.hwndFocus;
    }
    LPARAM key=1|(MapVirtualKeyW(VK_F5,0)<<16);
    return PostMessageW(target,WM_KEYDOWN,VK_F5,key) &&
           PostMessageW(target,WM_KEYUP,VK_F5,key|0xc0000000u);
}

// A real-time, memory-only ETW session with the OpenKey keyword only.
// Reject unrelated PIDs before reading any payload. Retain just counts and QPC
// times, never values, registry paths, program names or screenshots.
struct ScanTrace {
    static constexpr GUID provider={0x70eb4f03,0xc1de,0x4f73,{0xa0,0x51,0x33,0xd1,0x3d,0x54,0x13,0xbd}};
    struct Props {EVENT_TRACE_PROPERTIES p;wchar_t name[256];} props={};
    std::wstring session=L"UnlatchListTime-"+unique();
    TRACEHANDLE handle=0,reader=INVALID_PROCESSTRACE_HANDLE;
    std::thread consumer;
    EVENT_TRACE_LOGFILEW log={};
    std::atomic<DWORD> pid;
    std::atomic<long long> begin{0};
    std::atomic<long long> end{LLONG_MAX};
    unsigned int opened=0,roots=0,events=0,lost=0;
    long long last=0,first=0,anyLast=0;
    ULONG status=0;
    bool active=false;
    static void WINAPI event(PEVENT_RECORD rec) noexcept {
        auto* s=static_cast<ScanTrace*>(rec->UserContext);
        const auto& e=rec->EventHeader;
        if(!s||e.ProcessId!=s->pid||e.EventDescriptor.Id!=2||!IsEqualGUID(e.ProviderId,provider))return;
        auto stamp=e.TimeStamp.QuadPart;
        if(!s->begin || stamp<s->begin||stamp>s->end)return;
        s->events++;
        s->anyLast=std::max(s->anyLast,stamp);
        // Event 2: two pointers, status and disposition, then UTF-16 base
        // and relative key names. Strings are bounded by the event size.
        size_t skip=(e.Flags & EVENT_HEADER_FLAG_32_BIT_HEADER)?16:24;
        if(!rec->UserData||rec->UserDataLength<=skip+2)return;
        const wchar_t* p=(const wchar_t*)((const BYTE*)rec->UserData+skip);
        size_t len=(rec->UserDataLength-skip)/2,base=wcsnlen_s(p,len);
        if(base>=len)return;
        size_t rel=wcsnlen_s(p+base+1,len-base-1);
        if(rel>=len-base-1||base+rel>2045)return;
        wchar_t path[2048]={};size_t n=0;
        for(size_t i=0;i<base;++i)path[n++]=p[i];
        if(base && rel && path[n-1]!=L'\\' && p[base+1]!=L'\\')path[n++]=L'\\';
        for(size_t i=0;i<rel;++i)path[n++]=p[base+1+i];
#ifdef SCAN_ONLY
        observedKey(stamp,path,p+base+1,rec->UserData,skip);
#endif
        const wchar_t* key=L"\\currentversion\\uninstall";
        auto mil=wcslen(key);
        if(n<mil)return;
        for(size_t i=0;i+mil<=n;++i){
            if(path[i]!=L'\\' || _wcsnicmp(path+i,key,mil)!=0)continue;
            if(i+mil==n){s->roots++;return;}
            if(path[i+mil]!=L'\\'||i+mil+1==n)return;
            if(!s->first||stamp<s->first)s->first=stamp;
            s->last=std::max(s->last,stamp);
            s->opened++;
            return;
        }
    }
    explicit ScanTrace(DWORD id):pid(id) {}
    void start(){
        auto& p=props.p;
        p.Wnode.BufferSize=sizeof props;
        p.Wnode.Flags=WNODE_FLAG_TRACED_GUID;
        p.Wnode.ClientContext=1;
        p.BufferSize=64;p.MinimumBuffers=16;p.MaximumBuffers=128;
        p.LogFileMode=EVENT_TRACE_REAL_TIME_MODE;p.FlushTimer=1;
        p.LoggerNameOffset=offsetof(Props,name);
        status=StartTraceW(&handle,session.c_str(),&p);
        if(status)return;
        active=true;
        log.LoggerName=const_cast<wchar_t*>(session.c_str());
        log.ProcessTraceMode=PROCESS_TRACE_MODE_REAL_TIME|PROCESS_TRACE_MODE_EVENT_RECORD|PROCESS_TRACE_MODE_RAW_TIMESTAMP;
        log.Context=this;log.EventRecordCallback=event;
        reader=OpenTraceW(&log);
        if(reader==INVALID_PROCESSTRACE_HANDLE){status=GetLastError();return;}
        consumer=std::thread([this]{ProcessTrace(&reader,1,nullptr,nullptr);});
        status=EnableTraceEx2(handle,&provider,EVENT_CONTROL_CODE_ENABLE_PROVIDER,
            TRACE_LEVEL_VERBOSE,0x2000,0,0,nullptr);
    }
    void stop(){
        if(!active)return;
        EnableTraceEx2(handle,&provider,EVENT_CONTROL_CODE_DISABLE_PROVIDER,0,0,0,0,nullptr);
        ULONG stopCode=ControlTraceW(handle,nullptr,&props.p,EVENT_TRACE_CONTROL_STOP);
        if(stopCode&&!status)status=stopCode;
        lost=props.p.EventsLost+props.p.RealTimeBuffersLost;
        if(stopCode && reader!=INVALID_PROCESSTRACE_HANDLE)CloseTrace(reader);
        if(consumer.joinable())consumer.join();
        if(!stopCode && reader!=INVALID_PROCESSTRACE_HANDLE)CloseTrace(reader);
        active=false;
    }
    ~ScanTrace(){stop();}
};

struct Stats {
    double latency=-1,span=-1,quiet=-1,cpuMs=-1,allKeys=-1;
    unsigned opens=0,events=0,roots=0,lost=0,status=0;
};
static Stats refresh(Window &w,HANDLE proc,bool mainOnly) {
    ScanTrace trace(w.pid);
    trace.start();
    Sleep(180);
    Stats r;
    double before=cpu(proc);
    auto previous=cycles(proc);
    long long start=qpc(),busy=0;
    trace.begin=start;
    check(sendRefresh(w,mainOnly),"F5 could not be posted");
    // Record the end of a CPU burst independently, never as an assumed
    // marker for registry enumeration. 250 ms of quiet confirms a burst.
    for(int i=1;i<=250;++i){
        waitUntil(start,10*i);
        auto current=cycles(proc);
        auto now=qpc();
        if(r.quiet<0){
            if(current-previous>1000000)busy=now;
            if(busy && ms(busy,now)>=250)r.quiet=ms(start,busy);
        }
        previous=current;
    }
    trace.end=qpc();
    r.cpuMs=cpu(proc)-before;
    trace.stop();
    r.opens=trace.opened;r.events=trace.events;r.roots=trace.roots;
    r.status=trace.status;r.lost=trace.lost;
    if(trace.anyLast && !trace.lost && !trace.status)r.allKeys=ms(start,trace.anyLast);
    if(r.opens>=10&&!r.status&&!r.lost && trace.last>=trace.first && ms(start,trace.last)<2250){
        r.latency=ms(start,trace.last);
        r.span=ms(trace.first,trace.last);
    }
    return r;
}

static std::wstring exe(bool revo){
    return root+(revo?L"RevoUninstaller_Portable\\x64\\RevoUn.exe":L"Unlatch.exe");
}
static bool trial(int pair,bool revo,bool mainOnly){
    std::wstring path=exe(revo),cwd=path.substr(0,path.find_last_of(L"\\"));
    STARTUPINFOW si={sizeof si};PROCESS_INFORMATION pi={};
    long long start=qpc();
    check(CreateProcessW(path.c_str(),nullptr,nullptr,nullptr,FALSE,0,nullptr,cwd.c_str(),&si,&pi)!=0,"Launch failed");
    Handle p(pi.hProcess),th(pi.hThread);
    Window w{pi.dwProcessId,revo};
    const char* app=revo?"Revo":"Unlatch";
    try{
        while(ms(start,qpc())<15000){
            EnumWindows(findWindow,(LPARAM)&w);
            if(w.handle)break;
            check(WaitForSingleObject(p.h,1)==WAIT_TIMEOUT,"App exited during launch");
            Sleep(3);
        }
        check(w.handle!=nullptr,"Main window not found");
        auto shown=qpc();
        waitUntil(start,5000);
        auto stop=qpc();
        double total=cpu(p.h);
        PROCESS_MEMORY_COUNTERS_EX mem={};
        check(GetProcessMemoryInfo(p.h,(PROCESS_MEMORY_COUNTERS*)&mem,sizeof mem)!=0,"Memory read failed");
        logline("RESOURCE,%d,%s,%.3f,%llu,%llu,%.3f,%.3f,%u,%.6f,%d,%d",
                pair,app,ms(start,shown),(unsigned long long)mem.WorkingSetSize,
                (unsigned long long)mem.PrivateUsage,total,ms(start,stop),cpus,
                100*total/ms(start,stop)/cpus,w.width,w.height);
        auto r=refresh(w,p.h,mainOnly);
        logline("SCAN,%d,%s,%.3f,%.3f,%u,%u,%u,%u,%u,%.3f,%.3f,%s,%.3f",
            pair,app,r.latency,r.span,r.opens,r.roots,r.events,r.status,r.lost,r.quiet,r.cpuMs,mainOnly?"main":"focused",r.allKeys);
        DWORD owner=0; GetWindowThreadProcessId(w.handle,&owner);
        if(owner==w.pid)PostMessageW(w.handle,WM_CLOSE,0,0);
        check(WaitForSingleObject(p.h,30000)==WAIT_OBJECT_0,"Please close benchmark window");
        return r.latency>=0;
    }catch(...){
        DWORD owner=0;
        if(w.handle && GetWindowThreadProcessId(w.handle,&owner) && owner==w.pid)PostMessageW(w.handle,WM_CLOSE,0,0);
        throw;
    }
}

int wmain(int argc,wchar_t** argv) {
    if(argc!=2 || (wcscmp(argv[1],L"pair")&&wcscmp(argv[1],L"check")))return 2;
    const bool pair=wcscmp(argv[1],L"check")!=0;
    wchar_t buf[MAX_PATH]={};
    DWORD n=GetModuleFileNameW(nullptr,buf,MAX_PATH);if(!n||n>=MAX_PATH)return 1;
    root=std::wstring(buf,n);root.resize(root.find_last_of(L'\\')+1);
    Handle file(CreateFileW((root+L"trial-"+unique()+L".txt").c_str(),GENERIC_WRITE,
        FILE_SHARE_READ,nullptr,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,nullptr));
    if(file.h==INVALID_HANDLE_VALUE)return 1;
    HANDLE copy=nullptr;
    if(!DuplicateHandle(GetCurrentProcess(),file.h,GetCurrentProcess(),&copy,0,FALSE,DUPLICATE_SAME_ACCESS))return 1;
    output=_fdopen(_open_osfhandle((intptr_t)copy,0),"wt");
    if(!output)return 1;
    try {
        verify(exe(false),"d9667b6e063b7cf5f5e63eed68b2126b0cc361698610dc5633ff3c42af93a558");
        if(pair){
            verify(exe(true),"8d1af75dc31437cc4b8e78ceb7512685cc4f14d81b9854b658b805bd379377f5");
            verify(root+L"RevoUninstaller_Portable\\x64\\RevoSrp.exe","10c7163dcde61ae176d68130b2665be75f61aede5638b84734648f93563b36c8");
            verify(root+L"RevoUninstaller_Portable\\x64\\WinAppsDll.dll","48397f262055097e06ae5c328f6d866f19301c7807e5879ed487d9770962fb78");
        }
        SetProcessDPIAware();
        struct Resolution{ Resolution(){timeBeginPeriod(1);} ~Resolution(){timeEndPeriod(1);} } resolution;
        LARGE_INTEGER f; QueryPerformanceFrequency(&f);freq=f.QuadPart;
        cpus=GetActiveProcessorCount(ALL_PROCESSOR_GROUPS);
        logline("Desktop measurement v1. QPC %lld. Pair mode %d.",freq,int(pair));
        bool mainMode[2]={false,false};
        for(int i=0;i<=(pair?6:0);i++){
            for(int k=0;k<(pair?2:1);k++){
                bool revo=pair && ((i%2==0)?(k==0):(k==1));
                if(!trial(i,revo,mainMode[revo]) && i==0)mainMode[revo]=true;
                Sleep(420);
            }
        }
        logline("Complete");
        fclose(output);
        return 0;
    }catch(const std::exception& e){logline("Error: %s",e.what());fclose(output);return 1;}
}
