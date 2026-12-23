// A Store-style app with one text box: a CoreWindow, XAML and an app container,
// like the programs that come from the Microsoft Store.
#include <windows.h>

#include <winrt/Windows.ApplicationModel.Activation.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.UI.Xaml.Controls.h>
#include <winrt/Windows.UI.Xaml.h>

using winrt::Windows::ApplicationModel::Activation::LaunchActivatedEventArgs;
using winrt::Windows::UI::Xaml::Application;
using winrt::Windows::UI::Xaml::ApplicationT;
using winrt::Windows::UI::Xaml::Window;
using winrt::Windows::UI::Xaml::Controls::TextBox;

struct TextBoxApp : ApplicationT<TextBoxApp> {
    void OnLaunched(const LaunchActivatedEventArgs&) {
        Window::Current().Content(TextBox());
        Window::Current().Activate();
    }
};

int __stdcall wWinMain(HINSTANCE, HINSTANCE, PWSTR, int) {
    winrt::init_apartment();
    Application::Start([](auto&&) { winrt::make<TextBoxApp>(); });
    return 0;
}
