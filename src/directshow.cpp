#include <cstring>
#include <dshow.h>
#include <new>
#include <windows.h>
#include <wrl/client.h>

using Microsoft::WRL::ComPtr;

// Sample Grabber is shipped with DirectShow, but qedit.h is absent from modern
// SDKs.
struct SampleCallback : IUnknown {
  virtual HRESULT STDMETHODCALLTYPE SampleCB(double, IMediaSample *) = 0;
  virtual HRESULT STDMETHODCALLTYPE BufferCB(double, BYTE *, long) = 0;
};
struct Grabber : IUnknown {
  virtual HRESULT STDMETHODCALLTYPE SetOneShot(BOOL) = 0;
  virtual HRESULT STDMETHODCALLTYPE SetMediaType(const AM_MEDIA_TYPE *) = 0;
  virtual HRESULT STDMETHODCALLTYPE GetConnectedMediaType(AM_MEDIA_TYPE *) = 0;
  virtual HRESULT STDMETHODCALLTYPE SetBufferSamples(BOOL) = 0;
  virtual HRESULT STDMETHODCALLTYPE GetCurrentBuffer(long *, long *) = 0;
  virtual HRESULT STDMETHODCALLTYPE GetCurrentSample(IMediaSample **) = 0;
  virtual HRESULT STDMETHODCALLTYPE SetCallback(SampleCallback *, long) = 0;
};
static const GUID grabber_class = {
    0xc1f400a0,
    0x3f08,
    0x11d3,
    {0x9f, 0x0b, 0x00, 0x60, 0x08, 0x03, 0x9e, 0x37}};
static const GUID grabber_iid = {
    0x6b652fff,
    0x11fe,
    0x4fce,
    {0x92, 0xad, 0x02, 0x66, 0xb5, 0xd7, 0xc7, 0x8f}};
static const GUID callback_iid = {
    0x0579154a,
    0x2b53,
    0x4994,
    {0xb0, 0xd0, 0xe7, 0x73, 0x14, 0x8e, 0xff, 0x85}};
static const GUID null_renderer = {
    0xc1f400a4,
    0x3f08,
    0x11d3,
    {0x9f, 0x0b, 0x00, 0x60, 0x08, 0x03, 0x9e, 0x37}};
static thread_local const char *last_step = "initialization";
extern "C" const char *vm_step() { return last_step; }
#define CHECK(call)                                                            \
  do {                                                                         \
    last_step = #call;                                                         \
    HRESULT result = (call);                                                   \
    if (FAILED(result))                                                        \
      return result;                                                           \
  } while (0)

struct Apartment {
  HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
  ~Apartment() {
    if (SUCCEEDED(hr))
      CoUninitialize();
  }
};
using Visitor = void (*)(void *, const wchar_t *, const wchar_t *);
static HRESULT devices(Visitor visitor, void *context, const wchar_t *wanted,
                       IBaseFilter **output) {
  ComPtr<ICreateDevEnum> system;
  CHECK(CoCreateInstance(CLSID_SystemDeviceEnum, nullptr, CLSCTX_INPROC_SERVER,
                         IID_PPV_ARGS(&system)));
  ComPtr<IEnumMoniker> entries;
  CHECK(system->CreateClassEnumerator(CLSID_VideoInputDeviceCategory, &entries,
                                      0));
  if (!entries)
    return wanted ? VFW_E_NOT_FOUND : S_OK;
  ComPtr<IBindCtx> bind;
  CHECK(CreateBindCtx(0, &bind));
  ComPtr<IMoniker> entry;
  while (entries->Next(1, &entry, nullptr) == S_OK) {
    LPOLESTR id = nullptr;
    if (SUCCEEDED(entry->GetDisplayName(bind.Get(), nullptr, &id))) {
      bool match = wanted && wcscmp(wanted, id) == 0;
      if (visitor) {
        ComPtr<IPropertyBag> bag;
        VARIANT name;
        VariantInit(&name);
        if (SUCCEEDED(entry->BindToStorage(bind.Get(), nullptr,
                                           IID_PPV_ARGS(&bag))) &&
            SUCCEEDED(bag->Read(L"FriendlyName", &name, nullptr)) &&
            name.vt == VT_BSTR)
          visitor(context, id, name.bstrVal);
        VariantClear(&name);
      }
      CoTaskMemFree(id);
      if (match)
        return entry->BindToObject(bind.Get(), nullptr, IID_IBaseFilter,
                                   (void **)output);
    }
    entry.Reset();
  }
  return wanted ? VFW_E_NOT_FOUND : S_OK;
}
extern "C" HRESULT vm_list(Visitor visitor, void *context) {
  Apartment com;
  if (FAILED(com.hr) && com.hr != RPC_E_CHANGED_MODE)
    return com.hr;
  return devices(visitor, context, nullptr, nullptr);
}

// Graph owns the delivery thread. Stop it before releasing the callback's
// storage.
struct Stream final : SampleCallback {
  Apartment com;
  ComPtr<IGraphBuilder> graph;
  ComPtr<IMediaControl> control;
  ComPtr<Grabber> grabber;
  HANDLE ready = CreateEventW(nullptr, FALSE, FALSE, nullptr);
  SRWLOCK lock = SRWLOCK_INIT;
  BYTE *pixels = nullptr;
  long bytes = 0;
  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void **obj) override {
    if (!obj)
      return E_POINTER;
    *obj = nullptr;
    if (id != IID_IUnknown && id != callback_iid)
      return E_NOINTERFACE;
    *obj = static_cast<SampleCallback *>(this);
    AddRef();
    return S_OK;
  }
  // Lifetime is explicitly bounded by graph shutdown and callback detachment.
  ULONG STDMETHODCALLTYPE AddRef() override { return 2; }
  ULONG STDMETHODCALLTYPE Release() override { return 1; }
  HRESULT STDMETHODCALLTYPE SampleCB(double, IMediaSample *) override {
    return E_NOTIMPL;
  }
  HRESULT STDMETHODCALLTYPE BufferCB(double, BYTE *data, long size) override {
    if (size < bytes || !data)
      return S_OK;
    AcquireSRWLockExclusive(&lock);
    memcpy(pixels, data, bytes);
    ReleaseSRWLockExclusive(&lock);
    SetEvent(ready);
    return S_OK;
  }
  ~Stream() {
    if (control)
      control->Stop();
    if (grabber)
      grabber->SetCallback(nullptr, 1);
    grabber.Reset();
    control.Reset();
    graph.Reset();
    if (pixels)
      HeapFree(GetProcessHeap(), 0, pixels);
    if (ready)
      CloseHandle(ready);
  }
  HRESULT open(const wchar_t *id, int *width, int *height) {
    CHECK(com.hr);
    if (!ready)
      return E_OUTOFMEMORY;
    ComPtr<IBaseFilter> source, filter, sink;
    CHECK(devices(nullptr, nullptr, id, &source));
    CHECK(CoCreateInstance(CLSID_FilterGraph, nullptr, CLSCTX_INPROC_SERVER,
                           IID_PPV_ARGS(&graph)));
    ComPtr<ICaptureGraphBuilder2> builder;
    CHECK(CoCreateInstance(CLSID_CaptureGraphBuilder2, nullptr,
                           CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&builder)));
    CHECK(builder->SetFiltergraph(graph.Get()));
    CHECK(CoCreateInstance(grabber_class, nullptr, CLSCTX_INPROC_SERVER,
                           IID_PPV_ARGS(&filter)));
    CHECK(filter->QueryInterface(grabber_iid, (void **)grabber.GetAddressOf()));
    CHECK(CoCreateInstance(null_renderer, nullptr, CLSCTX_INPROC_SERVER,
                           IID_PPV_ARGS(&sink)));
    CHECK(graph->AddFilter(source.Get(), L"Camera"));
    CHECK(graph->AddFilter(filter.Get(), L"Frames"));
    CHECK(graph->AddFilter(sink.Get(), L"Output"));
    AM_MEDIA_TYPE format = {};
    format.majortype = MEDIATYPE_Video;
    format.subtype = MEDIASUBTYPE_RGB24;
    format.formattype = FORMAT_VideoInfo;
    CHECK(grabber->SetMediaType(&format));
    CHECK(builder->RenderStream(&PIN_CATEGORY_CAPTURE, &MEDIATYPE_Video,
                                source.Get(), filter.Get(), sink.Get()));
    CHECK(grabber->GetConnectedMediaType(&format));
    bool valid = format.formattype == FORMAT_VideoInfo &&
                 format.cbFormat >= sizeof(VIDEOINFOHEADER) && format.pbFormat;
    if (valid) {
      auto header =
          reinterpret_cast<VIDEOINFOHEADER *>(format.pbFormat)->bmiHeader;
      *width = header.biWidth;
      *height = header.biHeight;
      valid = header.biBitCount == 24 && *width > 0 && *width <= 8192 &&
              *height != 0 && *height >= -8192 && *height <= 8192;
    }
    CoTaskMemFree(format.pbFormat);
    if (format.pUnk)
      format.pUnk->Release();
    if (!valid)
      return VFW_E_INVALIDMEDIATYPE;
    bytes = ((*width * 3 + 3) & ~3) * abs(*height);
    pixels = (BYTE *)HeapAlloc(GetProcessHeap(), 0, bytes);
    if (!pixels)
      return E_OUTOFMEMORY;
    CHECK(grabber->SetCallback(this, 1));
    CHECK(graph.As(&control));
    CHECK(control->Run());
    return S_OK;
  }
};
extern "C" HRESULT vm_open(const wchar_t *id, Stream **out, int *width,
                           int *height) {
  void *storage = HeapAlloc(GetProcessHeap(), 0, sizeof(Stream));
  if (!storage)
    return E_OUTOFMEMORY;
  auto stream = new (storage) Stream;
  HRESULT hr = stream->open(id, width, height);
  if (FAILED(hr)) {
    stream->~Stream();
    HeapFree(GetProcessHeap(), 0, stream);
    return hr;
  }
  *out = stream;
  return S_OK;
}
extern "C" HRESULT vm_read(Stream *stream, BYTE *out, size_t len) {
  if (len != (size_t)stream->bytes)
    return E_INVALIDARG;
  DWORD result = WaitForSingleObject(stream->ready, 100);
  if (result == WAIT_TIMEOUT)
    return S_FALSE;
  if (result != WAIT_OBJECT_0)
    return E_FAIL;
  AcquireSRWLockShared(&stream->lock);
  memcpy(out, stream->pixels, len);
  ReleaseSRWLockShared(&stream->lock);
  return S_OK;
}
extern "C" void vm_close(Stream *stream) {
  stream->~Stream();
  HeapFree(GetProcessHeap(), 0, stream);
}
