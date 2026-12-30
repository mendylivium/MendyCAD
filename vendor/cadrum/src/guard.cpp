#include "guard.h"

#include <cstdint>

#if defined(_WIN32) && defined(_MSC_VER)

#include <windows.h>
#include <malloc.h>

namespace cadrum {

// What a fault raises, and C++ exceptions nobody caught before (0xE06D7363).
// Breakpoints and all else go on.
static int is_fault(unsigned long code) {
    switch (code) {
    case EXCEPTION_ACCESS_VIOLATION:
    case EXCEPTION_IN_PAGE_ERROR:
    case EXCEPTION_ILLEGAL_INSTRUCTION:
    case EXCEPTION_INT_DIVIDE_BY_ZERO:
    case EXCEPTION_STACK_OVERFLOW:
    case 0xE06D7363:
        return EXCEPTION_EXECUTE_HANDLER;
    default:
        return EXCEPTION_CONTINUE_SEARCH;
    }
}

// (No objects with destructors here: __try does not go with them.)
int run_guarded(void (*f)(void*), void* p) {
    unsigned long code = 0;
    __try {
        f(p);
    } __except (code = GetExceptionCode(), is_fault(code)) {
        if (code == EXCEPTION_STACK_OVERFLOW) _resetstkoflw();
        return static_cast<int>(code);
    }
    return 0;
}

} // namespace cadrum

#elif !defined(__wasm__) && (defined(__unix__) || defined(__APPLE__))

#include <csetjmp>
#include <csignal>
#include <mutex>

namespace cadrum {

// Where the guarded call of this thread began, if one is under way.
static thread_local sigjmp_buf* t_top = nullptr;

static const int FAULTS[] = {SIGSEGV, SIGBUS, SIGFPE, SIGILL};
static struct sigaction g_before[4];

static void on_fault(int sig, siginfo_t* info, void* context) {
    // (Not one sent by another program.)
    if (t_top != nullptr && info != nullptr && info->si_code > 0) siglongjmp(*t_top, sig);
    // Not ours: as it would have gone without us.
    for (int i = 0; i < 4; ++i) {
        if (FAULTS[i] != sig) continue;
        const struct sigaction& was = g_before[i];
        if (was.sa_flags & SA_SIGINFO) {
            was.sa_sigaction(sig, info, context);
        } else if (was.sa_handler != SIG_DFL && was.sa_handler != SIG_IGN) {
            was.sa_handler(sig);
        } else {
            // It happens again on return, and ends the program then.
            sigaction(sig, &was, nullptr);
            if (info == nullptr || info->si_code <= 0) raise(sig);
        }
    }
}

static void install() {
    static std::once_flag once;
    std::call_once(once, [] {
        struct sigaction act = {};
        act.sa_sigaction = on_fault;
        sigemptyset(&act.sa_mask);
        // On the stack kept for signals, so that a stack run out is told as
        // well; and not held back while it is dealt with, as it is left by a
        // jump.
        act.sa_flags = SA_SIGINFO | SA_ONSTACK | SA_NODEFER;
        for (int i = 0; i < 4; ++i) sigaction(FAULTS[i], &act, &g_before[i]);
    });
}

int run_guarded(void (*f)(void*), void* p) {
    install();
    // Back to the call around this one at the end, however it ends.
    struct Top {
        sigjmp_buf* before;
        ~Top() { t_top = before; }
    } top{t_top};
    sigjmp_buf here;
#if defined(__APPLE__)
    // With the signal state: a jump that does not put it back leaves macOS
    // thinking that the stack for signals is in use, and the next stack that
    // runs out would end the program.
    int sig = sigsetjmp(here, 1);
#else
    int sig = sigsetjmp(here, 0);
#endif
    if (sig != 0) return sig;
    t_top = &here;
    f(p);
    return 0;
}

} // namespace cadrum

#else

// (WebAssembly: there are no signals, and nothing comes back from a trap.)
namespace cadrum {
int run_guarded(void (*f)(void*), void* p) {
    f(p);
    return 0;
}
} // namespace cadrum

#endif

namespace cadrum {

// (Told in no way that lets the compiler see that it cannot be meant.)
static volatile std::uintptr_t s_nowhere = 0;
static volatile int s_deep = 0;

#if defined(_MSC_VER)
__declspec(noinline)
#else
__attribute__((noinline))
#endif
static int deeper(int n, volatile char* above) {
    volatile char here[4096];
    here[n % 4096] = above != nullptr ? above[0] : 1;
    if (n < s_deep) return here[0];
    int more = deeper(n + 1, here);
    return more + here[n % 4096];
}

void fault_on_purpose(bool overflow) {
    if (overflow) {
        s_deep = deeper(0, nullptr) * 0;
    } else {
        *reinterpret_cast<volatile int*>(s_nowhere) = 1;
    }
}

} // namespace cadrum
