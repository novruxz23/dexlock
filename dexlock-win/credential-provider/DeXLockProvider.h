#pragma once
#include <credentialprovider.h>
#include <windows.h>
#include <memory>
#include "IpcClient.h"

// Unique CLSID for DeXLock Credential Provider
// {A7D4F120-9C3B-4E1A-8B55-2F8C1E90D101}
DEFINE_GUID(CLSID_DeXLockProvider,
    0xa7d4f120, 0x9c3b, 0x4e1a, 0x8b, 0x55, 0x2f, 0x8c, 0x1e, 0x90, 0xd1, 0x01);

class DeXLockProvider final : public ICredentialProvider {
public:
    DeXLockProvider();
    ~DeXLockProvider();

    // IUnknown
    IFACEMETHODIMP_(ULONG) AddRef() override;
    IFACEMETHODIMP_(ULONG) Release() override;
    IFACEMETHODIMP QueryInterface(REFIID riid, void** ppv) override;

    // ICredentialProvider
    IFACEMETHODIMP SetUsageScenario(CREDENTIAL_PROVIDER_USAGE_SCENARIO cpus, DWORD dwFlags) override;
    IFACEMETHODIMP SetSerialization(const CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION* pcpcs) override;
    IFACEMETHODIMP Advise(ICredentialProviderEvents* pcpe, UINT_PTR upAdviseContext) override;
    IFACEMETHODIMP UnAdvise() override;
    IFACEMETHODIMP GetFieldDescriptorCount(DWORD* pdwCount) override;
    IFACEMETHODIMP GetFieldDescriptorAt(DWORD dwIndex, CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR** ppcpfd) override;
    IFACEMETHODIMP GetCredentialCount(DWORD* pdwCount, DWORD* pdwDefault, BOOL* pbAutoLogonWithDefault) override;
    IFACEMETHODIMP GetCredentialAt(DWORD dwIndex, ICredentialProviderCredential** ppcpc) override;

    void OnDaemonEvent(const std::string& jsonLine);

private:
    LONG m_refCount = 1;
    CREDENTIAL_PROVIDER_USAGE_SCENARIO m_cpus = CPUS_INVALID;
    ICredentialProviderEvents* m_events = nullptr;
    UINT_PTR m_adviseContext = 0;
    bool m_unlockApproved = false;
    std::unique_ptr<IpcClient> m_ipcClient;
};
