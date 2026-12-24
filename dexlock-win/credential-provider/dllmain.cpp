#include <windows.h>
#include <unknwn.h>
#include <shlwapi.h>
#include <initguid.h>
#include "DeXLockProvider.h"

static LONG g_cRef = 0;

class ClassFactory final : public IClassFactory {
public:
    IFACEMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&g_cRef); }
    IFACEMETHODIMP_(ULONG) Release() override { return InterlockedDecrement(&g_cRef); }
    IFACEMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        static const QITAB qit[] = { QITABENT(ClassFactory, IClassFactory), { 0 } };
        return QISearch(this, qit, riid, ppv);
    }
    IFACEMETHODIMP CreateInstance(IUnknown* pUnkOuter, REFIID riid, void** ppv) override {
        if (pUnkOuter) return CLASS_E_NOAGGREGATION;
        auto* provider = new (std::nothrow) DeXLockProvider();
        if (!provider) return E_OUTOFMEMORY;
        HRESULT hr = provider->QueryInterface(riid, ppv);
        provider->Release();
        return hr;
    }
    IFACEMETHODIMP LockServer(BOOL bLock) override {
        if (bLock) InterlockedIncrement(&g_cRef);
        else InterlockedDecrement(&g_cRef);
        return S_OK;
    }
};

BOOL WINAPI DllMain(HINSTANCE /*hInst*/, DWORD /*dwReason*/, LPVOID /*lpReserved*/) {
    return TRUE;
}

STDAPI DllCanUnloadNow() {
    return g_cRef > 0 ? S_FALSE : S_OK;
}

STDAPI DllGetClassObject(REFCLSID rclsid, REFIID riid, void** ppv) {
    if (rclsid != CLSID_DeXLockProvider) return CLASS_E_CLASSNOTAVAILABLE;
    static ClassFactory factory;
    return factory.QueryInterface(riid, ppv);
}
