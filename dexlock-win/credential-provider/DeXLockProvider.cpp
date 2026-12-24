#include "DeXLockProvider.h"
#include <shlwapi.h>
#include <new>

// Field descriptors exposed to LogonUI.exe
enum DEXLOCK_FIELD_ID {
    DFI_TILEIMAGE = 0,
    DFI_LARGE_TEXT = 1,
    DFI_STATUS_TEXT = 2,
    DFI_FALLBACK_PASSWORD = 3,
    DFI_SUBMIT_BUTTON = 4,
    DFI_NUM_FIELDS = 5
};

static const CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR s_fieldDescriptors[DFI_NUM_FIELDS] = {
    { DFI_TILEIMAGE, CPFT_TILE_IMAGE, const_cast<LPWSTR>(L"Icon") },
    { DFI_LARGE_TEXT, CPFT_LARGE_TEXT, const_cast<LPWSTR>(L"DeXLock") },
    { DFI_STATUS_TEXT, CPFT_SMALL_TEXT, const_cast<LPWSTR>(L"Waiting for phone...") },
    { DFI_FALLBACK_PASSWORD, CPFT_PASSWORD_TEXT, const_cast<LPWSTR>(L"Telefonum yanımda değil") },
    { DFI_SUBMIT_BUTTON, CPFT_SUBMIT_BUTTON, const_cast<LPWSTR>(L"Unlock") },
};

DeXLockProvider::DeXLockProvider() : m_ipcClient(std::make_unique<IpcClient>()) {}

DeXLockProvider::~DeXLockProvider() {
    if (m_ipcClient) m_ipcClient->Stop();
    if (m_events) m_events->Release();
}

IFACEMETHODIMP_(ULONG) DeXLockProvider::AddRef() {
    return InterlockedIncrement(&m_refCount);
}

IFACEMETHODIMP_(ULONG) DeXLockProvider::Release() {
    LONG count = InterlockedDecrement(&m_refCount);
    if (count == 0) delete this;
    return count;
}

IFACEMETHODIMP DeXLockProvider::QueryInterface(REFIID riid, void** ppv) {
    static const QITAB qit[] = {
        QITABENT(DeXLockProvider, ICredentialProvider),
        { 0 }
    };
    return QISearch(this, qit, riid, ppv);
}

IFACEMETHODIMP DeXLockProvider::SetUsageScenario(CREDENTIAL_PROVIDER_USAGE_SCENARIO cpus, DWORD /*dwFlags*/) {
    switch (cpus) {
        case CPUS_LOGON:
        case CPUS_UNLOCK_WORKSTATION:
            m_cpus = cpus;
            return S_OK;
        default:
            return E_NOTIMPL;
    }
}

IFACEMETHODIMP DeXLockProvider::SetSerialization(const CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION* /*pcpcs*/) {
    return E_NOTIMPL;
}

IFACEMETHODIMP DeXLockProvider::Advise(ICredentialProviderEvents* pcpe, UINT_PTR upAdviseContext) {
    if (m_events) {
        m_events->Release();
        m_events = nullptr;
    }
    m_events = pcpe;
    if (m_events) m_events->AddRef();
    m_adviseContext = upAdviseContext;

    // Start listening for Ed25519 unlock approval from the Rust daemon
    m_ipcClient->Start([this](const std::string& line) {
        this->OnDaemonEvent(line);
    });
    return S_OK;
}

IFACEMETHODIMP DeXLockProvider::UnAdvise() {
    if (m_ipcClient) m_ipcClient->Stop();
    if (m_events) {
        m_events->Release();
        m_events = nullptr;
    }
    m_adviseContext = 0;
    return S_OK;
}

IFACEMETHODIMP DeXLockProvider::GetFieldDescriptorCount(DWORD* pdwCount) {
    if (!pdwCount) return E_INVALIDARG;
    *pdwCount = DFI_NUM_FIELDS;
    return S_OK;
}

IFACEMETHODIMP DeXLockProvider::GetFieldDescriptorAt(DWORD dwIndex, CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR** ppcpfd) {
    if (!ppcpfd || dwIndex >= DFI_NUM_FIELDS) return E_INVALIDARG;
    auto* desc = static_cast<CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR*>(
        CoTaskMemAlloc(sizeof(CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR)));
    if (!desc) return E_OUTOFMEMORY;

    desc->dwFieldID = s_fieldDescriptors[dwIndex].dwFieldID;
    desc->cpft = s_fieldDescriptors[dwIndex].cpft;
    SHStrDupW(s_fieldDescriptors[dwIndex].pszLabel, &desc->pszLabel);
    *ppcpfd = desc;
    return S_OK;
}

IFACEMETHODIMP DeXLockProvider::GetCredentialCount(DWORD* pdwCount, DWORD* pdwDefault, BOOL* pbAutoLogonWithDefault) {
    if (!pdwCount || !pdwDefault || !pbAutoLogonWithDefault) return E_INVALIDARG;
    *pdwCount = 1;
    *pdwDefault = 0;
    // Trigger automatic logon in LogonUI.exe as soon as daemon sends `unlock_approved`
    *pbAutoLogonWithDefault = m_unlockApproved ? TRUE : FALSE;
    return S_OK;
}

IFACEMETHODIMP DeXLockProvider::GetCredentialAt(DWORD /*dwIndex*/, ICredentialProviderCredential** ppcpc) {
    // Production integration note:
    // Return a concrete ICredentialProviderCredential instance whose GetSerialization()
    // calls `CryptUnprotectData` (CRYPTPROTECT_LOCAL_MACHINE) on the DPAPI-protected
    // Windows password blob and packs KERB_INTERACTIVE_UNLOCK_LOGON for LSA.
    if (!ppcpc) return E_INVALIDARG;
    *ppcpc = nullptr;
    return E_NOTIMPL;
}

void DeXLockProvider::OnDaemonEvent(const std::string& jsonLine) {
    if (jsonLine.find("\"unlock_approved\"") != std::string::npos) {
        m_unlockApproved = true;
        if (m_events) {
            m_events->CredentialsChanged(m_adviseContext);
        }
    }
}
