// Slang 3024065830519bee5e45a13599ee5a6051edd90b without unwinding.
use rslang::signal::{SignalType, handle_signal};

fn main() {
    handle_signal(SignalType::UNEXPECTED, None)
}
