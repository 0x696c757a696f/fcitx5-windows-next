#pragma once

namespace fcitx::windows::engine {

// Makes the engine say why it ends when it ends by a failure: an exception nobody caught, an
// abort, an access violation. The words go to the error stream, which the launcher keeps for
// its record of failed starts. Windows Error Reporting may be turned off, and then nothing
// else says it. A C runtime call that rejects its argument fails with an error instead of
// ending the process. Costs nothing until the failure.
void reportFatalErrors();

} // namespace fcitx::windows::engine
