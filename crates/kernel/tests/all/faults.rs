//! A fault within OpenCASCADE (it reads through a null pointer now and then)
//! is an error of the call, not the end of the program.

use cadrum::occt::fault_on_purpose;
use cadrum::DVec3;

#[test]
fn a_fault_comes_back_as_an_error() {
    let try_all = || {
        for i in 0..40 {
            let Err(e) = fault_on_purpose(i % 4 == 3) else { panic!("{i}: no fault") };
            assert!(e.contains("broke down"), "{e}");
            // What works goes on working after it.
            let c = cadrum::Solid::cube(DVec3::ZERO, DVec3::splat(10.0));
            assert!((c.volume() - 1000.0).abs() < 1e-6);
        }
    };
    try_all();
    // On more threads at once, each with its own.
    let all: Vec<_> = (0..4).map(|_| std::thread::spawn(try_all)).collect();
    all.into_iter().for_each(|t| t.join().unwrap());
}
