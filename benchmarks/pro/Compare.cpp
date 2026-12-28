// Initial installed-program scan in Unlatch and Revo Pro 5.5.6.
// Compiled separately using the common Windows helpers in Measure.cpp.
#include <cstdint>
static void observedKey(long long,const wchar_t*,const wchar_t*,const void*,size_t) noexcept;
#define SCAN_ONLY
#define wmain resource_benchmark
// Unlatch and Revo Pro 5.5.6 - Windows x64 desktop measurements.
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


static std::wstring exe(bool revo){
    return revo?LR"(C:\Program Files\VS Revo Group\Revo Uninstaller Pro\RevoUninPro.exe)":root+L"Unlatch.exe";
}
// Only close visible windows belonging to the child we started. Pro may
// display a separate trial reminder on exit. No buttons or links are clicked.
static void finish(HANDLE proc,DWORD pid) {
    for(int i=0;i<60;++i){
        if(WaitForSingleObject(proc,500)==WAIT_OBJECT_0)return;
        if(i==3 || i==10 || i==25){
            EnumWindows([](HWND h, LPARAM p)->BOOL{
                DWORD owner=0;
                if(IsWindowVisible(h)&&IsWindowEnabled(h)&&GetWindowThreadProcessId(h,&owner)&&owner==(DWORD)p)PostMessageW(h,WM_CLOSE,0,0);
                return TRUE;
            },(LPARAM)pid);
        }
    }
    throw std::runtime_error("Please close the benchmark window");
}

#undef wmain
#include <map>
#include <string_view>

struct LessNoCase {
    using is_transparent=void;
    bool operator()(std::wstring_view a,std::wstring_view b)const noexcept{
        return CompareStringOrdinal(a.data(),int(a.size()),b.data(),int(b.size()),TRUE)==CSTR_LESS_THAN;
    }
};
static std::map<std::wstring,size_t,LessNoCase> dictionary;
static constexpr wchar_t installRoot[]=L"\\CurrentVersion\\Uninstall";
struct Sample {
    long long start=0,stop=0,newest=0;
    std::vector<long long> times;
    std::vector<long long> namesOnly;
    unsigned unique=0,absolute=0,relative=0,unchecked=0;
    bool valid=false;
    std::array<ULONGLONG,64> bases{};
    size_t count=0;
    Sample():times(dictionary.size()),namesOnly(dictionary.size()){}
};
static Sample* sample=nullptr;
static std::atomic<long long> latest{0};
static std::atomic<unsigned> records{0};
static void indexKeys(HKEY hive,const wchar_t* path,REGSAM view) {
    HKEY parent=nullptr;
    if(RegOpenKeyExW(hive,path,0,KEY_READ|view,&parent)!=ERROR_SUCCESS)return;
    for(DWORD i=0;;++i){
        wchar_t name[300]={}; DWORD len=300;
        auto rc=RegEnumKeyExW(parent,i,name,&len,nullptr,nullptr,nullptr,nullptr);
        if(rc==ERROR_NO_MORE_ITEMS)break;
        if(rc!=ERROR_SUCCESS)break;
        HKEY key=nullptr;
        if(RegOpenKeyExW(parent,name,REG_OPTION_OPEN_LINK,KEY_QUERY_VALUE|view,&key))continue;
        DWORD size=0,type=0;
        if(!RegQueryValueExW(key,L"DisplayName",nullptr,&type,nullptr,&size) &&
              (type==REG_SZ||type==REG_EXPAND_SZ)&&size>2){
            dictionary.emplace(name,dictionary.size());
        }
        RegCloseKey(key);
    }
    RegCloseKey(parent);
}
static bool endsWith(std::wstring_view path,std::wstring_view end) noexcept {
    return path.size()>=end.size() && _wcsnicmp(path.data()+path.size()-end.size(),end.data(),end.size())==0;
}
// The ETW OpenKey event may present either a full path or a relative name.
// Match relative opens against the parent handle previously seen for an
// Uninstall root. Only open events for existing DisplayName subkeys count.
static void observedKey(long long stamp,const wchar_t* full,const wchar_t* sub,
                        const void* payload,size_t skip) noexcept {
    if(!sample)return;
    DWORD status=0; ULONGLONG base=0,obj=0;size_t width=(skip-8)/2;
    const BYTE* b=(const BYTE*)payload;
    memcpy(&status,b+skip-8,4); if(status)return;
    memcpy(&base,b,width);memcpy(&obj,b+width,width);
    std::wstring_view path(full);
    if(endsWith(path,installRoot)){
        if(sample->count<sample->bases.size()&&obj)sample->bases[sample->count++]=obj;
        return;
    }
    auto cut=path.rfind(L'\\');
    bool absolute=cut!=std::wstring_view::npos && endsWith(path.substr(0,cut),installRoot);
    std::wstring_view leaf=absolute?path.substr(cut+1):std::wstring_view(sub);
    if(leaf.empty()||leaf.find(L'\\')!=std::wstring_view::npos)return;
    auto it=dictionary.find(leaf);
    if(it==dictionary.end())return;
    auto& nameTime=sample->namesOnly[it->second];
    if(!nameTime||stamp<nameTime)nameTime=stamp;
    if(absolute)++sample->absolute;
    else{
        bool parent=false;
        for(size_t i=0;i<sample->count;i++)if(base==sample->bases[i])parent=true;
        if(!parent){++sample->unchecked;return;}
        ++sample->relative;
    }
    auto &t=sample->times[it->second];
    if(t==0)++sample->unique;
    if(!t||stamp<t)t=stamp;
    sample->newest=std::max(stamp,sample->newest);
    latest=sample->newest;
    records=sample->unique;
}
// Time initial inventory access, with tracing already enabled before launch.
// No synthetic input. WM_CLOSE is sent solely to our own child after sampling.
static void captureLaunch(bool revo,int run,Sample& result,bool checkOnly) {
    auto path=exe(revo);std::wstring cwd=path.substr(0,path.find_last_of(L"\\"));
    STARTUPINFOW si={sizeof si}; PROCESS_INFORMATION pi={};
    latest=0; records=0; sample=&result;
    ScanTrace tr(0);
    tr.start();
    Sleep(300);
    result.start=qpc();
    tr.begin=result.start;
    check(CreateProcessW(path.c_str(),nullptr,nullptr,nullptr,FALSE,0,nullptr,cwd.c_str(),&si,&pi)!=0,"Launch failed");
    tr.pid=pi.dwProcessId;
    Handle p(pi.hProcess),thread(pi.hThread);
    Window w{pi.dwProcessId,revo};
    const char* app=revo?"Revo":"Unlatch";
    try{
        while(ms(result.start,qpc())<15000){
            EnumWindows(findWindow,(LPARAM)&w);
            if(w.handle)break;
            check(WaitForSingleObject(p.h,1)==WAIT_TIMEOUT,"App exited during startup");
            Sleep(3);
        }
        check(w.handle!=nullptr,"Responsive main window not found");
        auto shown=qpc();
        waitUntil(result.start,5000);
        auto stop=qpc();
        double total=cpu(p.h);
        PROCESS_MEMORY_COUNTERS_EX mem={};
        check(GetProcessMemoryInfo(p.h,(PROCESS_MEMORY_COUNTERS*)&mem,sizeof mem)!=0,"Memory read failed");
        double elapsed=ms(result.start,stop);
        logline("RESOURCE,%d,%s,%.3f,%llu,%llu,%.3f,%.3f,%u,%.6f,%d,%d",run,app,ms(result.start,shown),
            (unsigned long long)mem.WorkingSetSize,(unsigned long long)mem.PrivateUsage,total,elapsed,cpus,
            100*total/elapsed/cpus,w.width,w.height);
        auto lastCycles=cycles(p.h);
        auto lastBusy=qpc();
        for(int i=51;i<=250;i++){
            waitUntil(result.start,i*100.);
            check(WaitForSingleObject(p.h,0)==WAIT_TIMEOUT,"Early exit");
            if(!w.handle)EnumWindows(findWindow,(LPARAM)&w);
            auto nowCycles=cycles(p.h);
            auto now=qpc();
            if(nowCycles-lastCycles>12000000)lastBusy=now;
            lastCycles=nowCycles;
            // Wait for full coverage and give ETW an extra second to flush.
            // Recheck the two-second quiet interval after the final flush.
            if(i>=65 && w.handle && (records==dictionary.size() || i>=150) && latest &&
               ms(latest.load(),now)>=3200 && ms(lastBusy,now)>=1000)break;
            if(i>=50 && w.handle && (checkOnly||tr.status))break;
        }
        result.stop=qpc();tr.end=result.stop;
        tr.stop();sample=nullptr;
        double span=ms(result.start,result.stop);
        double last=result.newest?ms(result.start,result.newest):-1;
        double all=tr.anyLast?ms(result.start,tr.anyLast):-1;
        double quiet=ms(lastBusy,result.stop);
        result.valid=w.handle && !tr.status && !tr.lost && result.unique>=30 && span-last>=1999 && quiet>=999;
        unsigned nameCount=0;
        for(auto t:result.namesOnly)if(t)nameCount++;
        logline("DETAIL,%d,%s,%.3f,%u,%u,%u,%u,%u,%u,%u,%.3f,%.3f,%.3f,%u,%u,%u",
            run,app,span,result.unique,result.absolute,result.relative,result.unchecked,tr.events,
            tr.status,tr.lost,last,all,quiet,result.valid?1u:0u,tr.roots,nameCount);
    }catch(...){
        DWORD owner=0;
        if(w.handle && GetWindowThreadProcessId(w.handle,&owner) && owner==pi.dwProcessId)
            PostMessageW(w.handle,WM_CLOSE,0,0);
        throw;
    }
    DWORD owner=0;
    if(w.handle && GetWindowThreadProcessId(w.handle,&owner) && owner==pi.dwProcessId)
        PostMessageW(w.handle,WM_CLOSE,0,0);
    finish(p.h,pi.dwProcessId);
}

int wmain(int argc,wchar_t** argv) {
    if(argc!=2 || (wcscmp(argv[1],L"pair")&&wcscmp(argv[1],L"check")))return 2;
    const bool checkOnly=wcscmp(argv[1],L"check")==0;
    wchar_t buf[MAX_PATH]={};
    DWORD n=GetModuleFileNameW(nullptr,buf,MAX_PATH);if(!n||n>=MAX_PATH)return 1;
    root=std::wstring(buf,n);root.resize(root.find_last_of(L'\\')+1);
    auto logfile=root+L"launch-"+unique()+L".txt";
    HANDLE file=CreateFileW(logfile.c_str(),GENERIC_WRITE,FILE_SHARE_READ,nullptr,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,nullptr);
    if(file==INVALID_HANDLE_VALUE)return 1;
    output=_fdopen(_open_osfhandle((intptr_t)file,0),"wt");
    if(!output)return 1;
    try{
        verify(exe(false),"UNLATCH_SHA256");
        if(!checkOnly){
            verify(exe(true),"0ee5956cdb6cd2560ee791389dfeb57043037e9545f1a4a922b12fa425cbb07e");


        }
        cpus=GetActiveProcessorCount(ALL_PROCESSOR_GROUPS);
        SetProcessDPIAware();
        LARGE_INTEGER f;QueryPerformanceFrequency(&f);freq=f.QuadPart;
        struct Resolution{ Resolution(){timeBeginPeriod(1);} ~Resolution(){timeEndPeriod(1);} } resolution;
        auto path=L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
        indexKeys(HKEY_CURRENT_USER,path,KEY_WOW64_64KEY);
        indexKeys(HKEY_CURRENT_USER,L"SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",KEY_WOW64_64KEY);
        indexKeys(HKEY_LOCAL_MACHINE,path,KEY_WOW64_64KEY);
        indexKeys(HKEY_LOCAL_MACHINE,path,KEY_WOW64_32KEY);
        logline("INDEX,%zu",dictionary.size());
        std::vector<Sample> both[2];
        for(int i=0;i<=(checkOnly?0:6);++i){
            for(int k=0;k<(checkOnly?1:2);++k){
                bool revo=!checkOnly && (i%2==0?k==0:k==1);
                both[revo].emplace_back();
                captureLaunch(revo,i,both[revo].back(),checkOnly);
                Sleep(420);
            }
        }
        if(checkOnly){logline("Control only");fclose(output);return 0;}
        std::vector<size_t> common;
        for(size_t k=0;k<dictionary.size();++k){
            bool every=true;
            for(const auto& app:both){
                if(app.size()!=7)every=false;
                for(size_t run=1;run<app.size();++run)if(!app[run].times[k])every=false;
            }
            if(every)common.push_back(k);
        }
        logline("COMMON,%zu",common.size());
        for(int id=0;id<2;++id){
            for(size_t run=1;run<both[id].size();++run){
                const auto& s=both[id][run];
                long long last=0,first=LLONG_MAX;
                for(auto k:common){
                    last=std::max(last,s.times[k]);
                    first=std::min(first,s.times[k]);
                }
                logline("ACCESS,%zu,%s,%zu,%.3f,%.3f,%.3f,%u",run,id?"Revo":"Unlatch",common.size(),
                    last?ms(s.start,first):-1.,last?ms(s.start,last):-1.,
                    last?ms(first,last):-1.,s.valid?1u:0u);
            }
        }
        logline("Complete");fclose(output);return 0;
    }catch(const std::exception& e){logline("Error: %s",e.what());fclose(output);return 1;}
}
