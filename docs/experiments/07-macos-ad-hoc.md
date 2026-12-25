# Experiment 7: ad-hoc signed macOS app

**Result: open. Nothing has run on a Mac yet.**

The test app is ready in `experiments/mac`. It tries notifications, the Services entry, the local network permission, start at login and a Velopack update. The app type-checks for Apple silicon on Windows, without the Velopack part. The script passes a syntax check. That is all that is known.

## What to do on the Mac

1. Copy the folders `experiments/mac` and `experiments/bench` to the Mac, next to each other.
2. Install the Xcode command line tools and Rust. For the speed test also install `iperf3`, and for the update test the .NET SDK.
3. Run `bash run-on-mac.sh` in the `mac` folder and follow the questions.
4. Run `bash run-on-mac.sh remove` afterwards.

M7 depends on these answers. M1 needs only the speed test from experiment 3.
