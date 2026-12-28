// Initial installed-program scan in Unlatch and Revo Free Portable.
// Compiled separately using the common Windows helpers in Measure.cpp.
#include <cstdint>
static void observedKey(long long,const wchar_t*,const wchar_t*,const void*,size_t) noexcept;
#define SCAN_ONLY
#define wmain resource_benchmark
#include "Measure.cpp"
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
        auto lastCycles=cycles(p.h);
        auto lastBusy=qpc();
        for(int i=1;i<=600;i++){
            waitUntil(result.start,i*100.);
            check(WaitForSingleObject(p.h,0)==WAIT_TIMEOUT,"Early exit");
            if(!w.handle)EnumWindows(findWindow,(LPARAM)&w);
            auto nowCycles=cycles(p.h);
            auto now=qpc();
            if(nowCycles-lastCycles>12000000)lastBusy=now;
            lastCycles=nowCycles;
            // Wait for full coverage and give ETW an extra second to flush.
            // Recheck the two-second quiet interval after the final flush.
            if(i>=50 && w.handle && records==dictionary.size() && latest &&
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
    check(WaitForSingleObject(p.h,30000)==WAIT_OBJECT_0,"Please close benchmark window");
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
        verify(exe(false),"d9667b6e063b7cf5f5e63eed68b2126b0cc361698610dc5633ff3c42af93a558");
        if(!checkOnly){
            verify(exe(true),"8d1af75dc31437cc4b8e78ceb7512685cc4f14d81b9854b658b805bd379377f5");
            verify(root+L"RevoUninstaller_Portable\\x64\\RevoSrp.exe","10c7163dcde61ae176d68130b2665be75f61aede5638b84734648f93563b36c8");
            verify(root+L"RevoUninstaller_Portable\\x64\\WinAppsDll.dll","48397f262055097e06ae5c328f6d866f19301c7807e5879ed487d9770962fb78");
        }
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
