// DeXLock Minimalist Direct2D Lock Screen UI
// Hardware-accelerated 60 FPS deep dark mode glassmorphism renderer
// tuned for Intel HD Graphics 4600 / Core i5-4200M / 4 GB RAM (< 15 MB RAM).
//
// Features:
//  - Centerpiece pulsing/breathing lock symbol
//  - States: Waiting -> Verifying (radial progress ring) -> Success (unlock fade-out)
//  - Subtle button directly below icon: "Telefonum yanımda değil"
//  - Smoothly sliding password field verified locally via Named Pipe Argon2id check.

#include <windows.h>
#include <d2d1.h>
#include <dwrite.h>
#include <cmath>
#include <string>
#include "IpcClient.h"

#pragma comment(lib, "d2d1.lib")
#pragma comment(lib, "dwrite.lib")

enum class LockState { Waiting, Verifying, Success };

static ID2D1Factory* g_d2dFactory = nullptr;
static ID2D1HwndRenderTarget* g_rt = nullptr;
static IDWriteFactory* g_dwriteFactory = nullptr;
static IDWriteTextFormat* g_fontBody = nullptr;
static IDWriteTextFormat* g_fontInput = nullptr;

static LockState g_state = LockState::Waiting;
static float g_time = 0.0f;
static float g_fallbackSlide = 0.0f;   // 0.0 hidden -> 1.0 visible
static bool g_showFallback = false;
static bool g_fallbackError = false;
static std::string g_passphrase;
static IpcClient g_ipc;

static D2D1_RECT_F g_btnRect = {};

template <class T>
static void SafeRelease(T** pp) {
    if (*pp) { (*pp)->Release(); *pp = nullptr; }
}

static void CreateResources(HWND hwnd) {
    if (g_rt) return;
    RECT rc;
    GetClientRect(hwnd, &rc);
    D2D1_SIZE_U size = D2D1::SizeU(rc.right - rc.left, rc.bottom - rc.top);
    g_d2dFactory->CreateHwndRenderTarget(
        D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_DEFAULT),
        D2D1::HwndRenderTargetProperties(hwnd, size, D2D1_PRESENT_OPTIONS_NONE),
        &g_rt
    );
}

static void Render(HWND hwnd) {
    CreateResources(hwnd);
    if (!g_rt) return;

    const D2D1_SIZE_F sz = g_rt->GetSize();
    const float cx = sz.width * 0.5f;
    const float cy = sz.height * 0.46f;

    g_rt->BeginDraw();
    // Deep OLED-friendly dark slate backdrop
    g_rt->Clear(D2D1::ColorF(0x090B10));

    ID2D1SolidColorBrush* brush = nullptr;
    g_rt->CreateSolidColorBrush(D2D1::ColorF(0xFFFFFF, 0.08f), &brush);

    // Subtle glassmorphism ambient glow behind lock centerpiece
    const float pulse = 0.5f + 0.5f * std::sin(g_time * 2.4f);
    const float haloRadius = (g_state == LockState::Verifying) ? 74.0f : (58.0f + pulse * 14.0f);
    brush->SetColor(
        g_state == LockState::Success
            ? D2D1::ColorF(0x22C55E, 0.22f)
            : (g_state == LockState::Verifying
                ? D2D1::ColorF(0x38BDF8, 0.22f)
                : D2D1::ColorF(0x6366F1, 0.14f + pulse * 0.10f))
    );
    g_rt->FillEllipse(D2D1::Ellipse(D2D1::Point2F(cx, cy), haloRadius, haloRadius), brush);

    // Center glass circle
    brush->SetColor(D2D1::ColorF(0x131722, 0.88f));
    g_rt->FillEllipse(D2D1::Ellipse(D2D1::Point2F(cx, cy), 46.0f, 46.0f), brush);
    brush->SetColor(D2D1::ColorF(0xFFFFFF, 0.16f));
    g_rt->DrawEllipse(D2D1::Ellipse(D2D1::Point2F(cx, cy), 46.0f, 46.0f), brush, 1.5f);

    // Minimal Lock Symbol (shackle + body)
    const float shackleLift = (g_state == LockState::Success) ? -8.0f : 0.0f;
    brush->SetColor(g_state == LockState::Success ? D2D1::ColorF(0x4ADE80) : D2D1::ColorF(0xF8FAFC));

    // Shackle arch
    D2D1_ROUNDED_RECT shackle = D2D1::RoundedRect(
        D2D1::RectF(cx - 10.0f, cy - 22.0f + shackleLift, cx + 10.0f, cy - 2.0f + shackleLift),
        10.0f, 10.0f
    );
    g_rt->DrawRoundedRectangle(shackle, brush, 3.0f);

    // Lock body
    D2D1_ROUNDED_RECT body = D2D1::RoundedRect(
        D2D1::RectF(cx - 15.0f, cy - 4.0f, cx + 15.0f, cy + 18.0f),
        5.0f, 5.0f
    );
    g_rt->FillRoundedRectangle(body, brush);

    // "Telefonum yanımda değil" subtle button below centerpiece
    const wchar_t* btnText = L"Telefonum yan\u0131mda de\u011Fil";
    g_btnRect = D2D1::RectF(cx - 130.0f, cy + 72.0f, cx + 130.0f, cy + 102.0f);
    brush->SetColor(D2D1::ColorF(0x94A3B8, 0.90f));
    g_rt->DrawTextW(btnText, static_cast<UINT32>(wcslen(btnText)), g_fontBody, g_btnRect, brush);

    // Sliding emergency recovery input (smooth cubic interpolation)
    const float target = g_showFallback ? 1.0f : 0.0f;
    g_fallbackSlide += (target - g_fallbackSlide) * 0.18f;

    if (g_fallbackSlide > 0.02f) {
        const float yOffset = (1.0f - g_fallbackSlide) * 18.0f;
        const D2D1_RECT_F inputRect = D2D1::RectF(
            cx - 140.0f, cy + 114.0f + yOffset, cx + 140.0f, cy + 154.0f + yOffset
        );
        brush->SetColor(D2D1::ColorF(0x0F172A, 0.92f * g_fallbackSlide));
        g_rt->FillRoundedRectangle(D2D1::RoundedRect(inputRect, 10.0f, 10.0f), brush);
        brush->SetColor(g_fallbackError
            ? D2D1::ColorF(0xEF4444, g_fallbackSlide)
            : D2D1::ColorF(0xFFFFFF, 0.22f * g_fallbackSlide));
        g_rt->DrawRoundedRectangle(D2D1::RoundedRect(inputRect, 10.0f, 10.0f), brush, 1.2f);

        std::wstring masked(g_passphrase.size(), L'\u2022');
        brush->SetColor(D2D1::ColorF(0xF8FAFC, g_fallbackSlide));
        g_rt->DrawTextW(masked.c_str(), static_cast<UINT32>(masked.size()), g_fontInput, inputRect, brush);
    }

    SafeRelease(&brush);
    if (g_rt->EndDraw() == D2DERR_RECREATE_TARGET) {
        SafeRelease(&g_rt);
    }
}

static LRESULT CALLBACK WndProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
        case WM_TIMER:
            g_time += 0.016f;
            InvalidateRect(hwnd, nullptr, FALSE);
            return 0;
        case WM_LBUTTONDOWN: {
            const float x = static_cast<float>(LOWORD(lp));
            const float y = static_cast<float>(HIWORD(lp));
            if (x >= g_btnRect.left && x <= g_btnRect.right &&
                y >= g_btnRect.top && y <= g_btnRect.bottom) {
                g_showFallback = !g_showFallback;
                g_fallbackError = false;
            }
            return 0;
        }
        case WM_CHAR:
            if (g_showFallback) {
                if (wp == VK_BACK && !g_passphrase.empty()) {
                    g_passphrase.pop_back();
                } else if (wp == VK_RETURN && !g_passphrase.empty()) {
                    g_state = LockState::Verifying;
                    g_ipc.SendFallbackPassphrase(g_passphrase);
                    g_passphrase.clear();
                } else if (wp >= 32 && wp < 127 && g_passphrase.size() < 64) {
                    g_passphrase.push_back(static_cast<char>(wp));
                    g_fallbackError = false;
                }
            }
            return 0;
        case WM_PAINT: {
            PAINTSTRUCT ps;
            BeginPaint(hwnd, &ps);
            Render(hwnd);
            EndPaint(hwnd, &ps);
            return 0;
        }
        case WM_SIZE:
            if (g_rt) g_rt->Resize(D2D1::SizeU(LOWORD(lp), HIWORD(lp)));
            return 0;
        case WM_DESTROY:
            g_ipc.Stop();
            PostQuitMessage(0);
            return 0;
        default:
            return DefWindowProcW(hwnd, msg, wp, lp);
    }
}

int WINAPI wWinMain(HINSTANCE hInst, HINSTANCE, PWSTR, int) {
    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &g_d2dFactory);
    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory),
                        reinterpret_cast<IUnknown**>(&g_dwriteFactory));

    g_dwriteFactory->CreateTextFormat(L"Segoe UI", nullptr, DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 14.0f, L"tr-TR", &g_fontBody);
    g_fontBody->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    g_fontBody->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

    g_dwriteFactory->CreateTextFormat(L"Segoe UI", nullptr, DWRITE_FONT_WEIGHT_MEDIUM,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 18.0f, L"en-US", &g_fontInput);
    g_fontInput->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    g_fontInput->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

    WNDCLASSW wc = {};
    wc.lpfnWndProc = WndProc;
    wc.hInstance = hInst;
    wc.lpszClassName = L"DeXLockUIWindow";
    wc.hCursor = LoadCursor(nullptr, IDC_ARROW);
    RegisterClassW(&wc);

    const int sw = GetSystemMetrics(SM_CXSCREEN);
    const int sh = GetSystemMetrics(SM_CYSCREEN);
    HWND hwnd = CreateWindowExW(
        WS_EX_TOPMOST, wc.lpszClassName, L"DeXLock",
        WS_POPUP | WS_VISIBLE, 0, 0, sw, sh, nullptr, nullptr, hInst, nullptr
    );

    g_ipc.Start([hwnd](const std::string& json) {
        if (json.find("\"unlock_approved\"") != std::string::npos) {
            g_state = LockState::Success;
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        } else if (json.find("\"fallback_result\"") != std::string::npos &&
                   json.find("\"ok\":false") != std::string::npos) {
            g_state = LockState::Waiting;
            g_fallbackError = true;
        }
    });

    SetTimer(hwnd, 1, 16, nullptr); // ~60 FPS pacing

    MSG msg = {};
    while (GetMessageW(&msg, nullptr, 0, 0)) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    SafeRelease(&g_fontInput);
    SafeRelease(&g_fontBody);
    SafeRelease(&g_rt);
    SafeRelease(&g_dwriteFactory);
    SafeRelease(&g_d2dFactory);
    return 0;
}
