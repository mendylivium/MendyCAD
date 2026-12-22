#pragma once

// OpenCASCADE now and then reads through a null pointer on shapes it cannot
// deal with. That is no C++ exception: it ends the program, and with it what
// was not saved. A call run through here comes back with an error instead.
//
// What the call had made by then is lost (its destructors do not run): some
// memory, which is little beside an unsaved model. Only the thread of the call
// is looked after, not threads OpenCASCADE starts itself.

#include <exception>
#include <type_traits>
#include <utility>

namespace cadrum {

// Runs f(p). 0, or what kind of fault it ended with.
int run_guarded(void (*f)(void*), void* p);

// `catch (...)`, but for MSVC: there it may take a fault for an exception,
// and a stack run out would not be made good. All that is thrown ends in
// `run_guarded` there.
#if defined(_MSC_VER)
#define CADRUM_CATCH_REST(...)
#else
#define CADRUM_CATCH_REST(...) catch (...) { __VA_ARGS__ }
#endif

template <typename F>
int guarded(F& f) {
    return run_guarded([](void* p) { (*static_cast<F*>(p))(); }, &f);
}

// What `f` gives, or `bad` where it faults or throws: for what has no way to
// tell of an error.
template <typename R, typename F>
R guarded_or(R bad, F&& f) {
    R out = std::move(bad);
    auto run = [&] {
        try {
            out = f();
        } catch (const std::exception&) {
        }
        CADRUM_CATCH_REST()
    };
    guarded(run);
    return out;
}

template <typename F>
void guarded_void(F&& f) {
    auto run = [&] {
        try {
            f();
        } catch (const std::exception&) {
        }
        CADRUM_CATCH_REST()
    };
    guarded(run);
}

// A fault on purpose, to test all this.
void fault_on_purpose(bool overflow);

} // namespace cadrum

// What cxx calls for every function that returns a Result.
namespace rust {
namespace behavior {

template <typename Try, typename Fail>
static void trycatch(Try&& func, Fail&& fail) noexcept {
    auto run = [&] {
        try {
            func();
        } catch (const std::exception& e) {
            fail(e.what());
        }
        CADRUM_CATCH_REST(fail("OpenCASCADE failed at this");)
    };
    if (::cadrum::guarded(run) != 0) fail("OpenCASCADE broke down at this (a fault within it)");
}

} // namespace behavior
} // namespace rust
