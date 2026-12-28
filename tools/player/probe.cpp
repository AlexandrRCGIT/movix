// Linked only into the two disposable benchmark builds. Never accepts an
// external target. The compositor timestamp and QPC share a monotonic clock.
#include <windows.h>
#include <d3d11.h>
#include <dxgi.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <atomic>
#include <cstdint>
#include <thread>

using namespace winrt;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace winrt::Windows::Graphics::DirectX::Direct3D11;

static std::atomic<bool> running;
static std::thread worker;
static std::atomic<int> status;
static std::atomic<int64_t> frame_at, second_at, button_at;
static std::atomic<int> target, first, expected;
static std::atomic<int64_t> since;

extern "C" __declspec(dllexport) int64_t probe_now() {
    LARGE_INTEGER q, f;
    QueryPerformanceCounter(&q);
    QueryPerformanceFrequency(&f);
    return int64_t(double(q.QuadPart) * 10000000.0 / double(f.QuadPart));
}

extern "C" __declspec(dllexport) int64_t probe_begin(int frame, int button) {
    since = 0;
    target = frame;
    expected = button;
    first = -1;
    frame_at = second_at = button_at = 0;
    return since = probe_now();
}

static void capture(HWND hwnd) {
    init_apartment(apartment_type::multi_threaded);
    auto factory = get_activation_factory<GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
    GraphicsCaptureItem item{nullptr};
    check_hresult(factory->CreateForWindow(hwnd, guid_of<GraphicsCaptureItem>(), put_abi(item)));
    com_ptr<ID3D11Device> device;
    com_ptr<ID3D11DeviceContext> context;
    check_hresult(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION,
        device.put(), nullptr, context.put()));
    auto dxgi = device.as<IDXGIDevice>();
    com_ptr<IInspectable> inspectable;
    check_hresult(CreateDirect3D11DeviceFromDXGIDevice(dxgi.get(), inspectable.put()));
    auto pool = Direct3D11CaptureFramePool::CreateFreeThreaded(inspectable.as<IDirect3DDevice>(),
        DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, item.Size());
    auto session = pool.CreateCaptureSession(item);
    session.IsCursorCaptureEnabled(false);
    session.StartCapture();
    com_ptr<ID3D11Texture2D> staging;
    status = 1;
    while (running) {
        auto frame = pool.TryGetNextFrame();
        if (!frame) {
            Sleep(1);
            continue;
        }
        auto when = frame.SystemRelativeTime().count();
        auto start = since.load();
        if (!start || when < start) continue;
        auto access = frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
        com_ptr<ID3D11Texture2D> src;
        check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D), src.put_void()));
        D3D11_TEXTURE2D_DESC desc{};
        src->GetDesc(&desc);
        if (!staging) {
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
            desc.BindFlags = desc.MiscFlags = 0;
            desc.Height = 2;
            check_hresult(device->CreateTexture2D(&desc, nullptr, staging.put()));
            src->GetDesc(&desc);
        }
        // Only copy two scanlines. The upper one intersects an 80px
        // React state swatch, the middle one the fixture's binary counter.
        for (UINT i = 0; i < 2; ++i) {
            UINT y = i ? desc.Height / 2 : 65;
            D3D11_BOX box{0,y,0,desc.Width,y+1,1};
            context->CopySubresourceRegion(staging.get(), 0, 0, i, 0, src.get(), 0, &box);
        }
        D3D11_MAPPED_SUBRESOURCE mapped{};
        check_hresult(context->Map(staging.get(), 0, D3D11_MAP_READ, 0, &mapped));
        auto top = static_cast<const uint8_t*>(mapped.pData);
        auto line = top + mapped.RowPitch;
        auto pixel = [&](int col) {return line + 4 * (desc.Width * (2 * col + 1) / 32);};
        auto red = pixel(0), blue = pixel(15);
        bool valid = red[2] > 170 && red[1] < 80 && blue[0] > 170 && blue[1] < 80;
        int n = 0;
        for (int j = 0; j < 14; ++j) {
            auto g = pixel(j+1)[1];
            if (g > 175) n |= (1<<j);
            else if (g > 75) valid = false;
        }
        auto marker = top + 4 * 40;
        int button = marker[1] > 220 && marker[2] < 40 && marker[0] < 40 ? 1 :
                     marker[1] < 40 && marker[2] > 220 && marker[0] > 220 ? 0 : -1;
        context->Unmap(staging.get(), 0);
        if (since != start) continue;
        if (button >= 0 && button == expected && !button_at) button_at = when;
        if (valid && target >= 0) {
            if (first < 0 && abs(n - target) <= 3) {
                first = n;
                frame_at = when;
            } else if (first >= 0 && n > first && !second_at) second_at = when;
        }
    }
    session.Close();
    pool.Close();
}

extern "C" __declspec(dllexport) int probe_start(HWND hwnd) {
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    if (pid != GetCurrentProcessId() || worker.joinable()) return -1;
    SetWindowPos(hwnd, HWND_BOTTOM, 0,0,0,0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    running = true;
    worker = std::thread([hwnd] {
        try { capture(hwnd); }
        catch (...) { status = to_hresult(); }
    });
    return 0;
}
extern "C" __declspec(dllexport) void probe_stop() {
    running = false;
    if (worker.joinable()) worker.join();
}
extern "C" __declspec(dllexport) int64_t probe_read(int key) {
    switch (key) {
        case 0: return status;
        case 1: return frame_at;
        case 2: return second_at;
        case 3: return first;
        case 4: return button_at;
        default: return 0;
    }
}
