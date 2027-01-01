// Cross-host process fixture for the Slang 3024065830519bee5e45a13599ee5a6051edd90b flags.
use std::{
    env,
    io::{self, Read, Write},
    process, thread,
    time::Duration,
};
fn main() {
    match env::args().nth(1).as_deref().unwrap() {
        "rpc" => {
            use rslang::{
                json_rpc::Call,
                json_rpc_connection::{CallStyle, JsonRpcConnection},
            };
            let mut rpc = JsonRpcConnection::with_std_streams(CallStyle::Default, None).unwrap();
            for expected in [b"ping".as_slice(), b"quit"] {
                rpc.wait_for_result(10000).unwrap();
                let mut call = Call::default();
                rpc.get_rpc(&mut call).unwrap();
                assert_eq!(call.method.0, expected);
                if expected == b"ping" {
                    rpc.send_result(&42i32, &call.id).unwrap();
                }
            }
            process::exit(17);
        }
        "emit" => {
            io::stdout().write_all(b"a\r\nb\n\rc\rd\0x").unwrap();
            io::stderr().write_all(b"error\r\n").unwrap();
            io::stdout().flush().unwrap();
            process::exit(255)
        }
        "echo" => {
            let mut data = [0; 4];
            io::stdin().read_exact(&mut data).unwrap();
            io::stdout().write_all(&data).unwrap();
            print!("{}", env::args().nth(2).unwrap());
        }
        "unreadable" => {
            #[cfg(unix)]
            unsafe {
                let flags = libc::fcntl(0, libc::F_GETFL);
                assert!(flags >= 0);
                assert_eq!(flags & libc::O_ACCMODE, libc::O_WRONLY);
                let mut byte = 0u8;
                assert_eq!(libc::read(0, (&mut byte as *mut u8).cast(), 1), -1);
                assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::EBADF));
            }
            #[cfg(windows)]
            assert!(io::stdin().read(&mut [0]).is_err());
            print!("unreadable");
        }
        "eof" => {
            assert_eq!(io::stdin().read(&mut [0]).unwrap(), 0);
        }
        #[cfg(unix)]
        "closed-parent" => {
            use rslang::{
                command_line::CommandLine, process_util::Process, stream::StdStreamType::In,
            };
            let mut cmd = CommandLine::default();
            cmd.executable_location.set_name(b"sh");
            cmd.add_args([b"-c".as_slice(), b"read answer && test \"$answer\" = yes"]);
            // This isolated helper owns fd 0 and never accesses stdin again.
            assert_eq!(unsafe { libc::close(0) }, 0);
            let mut child = Process::create(&cmd, 0).unwrap();
            assert_eq!(child.stream(In).unwrap().write(b"yes\n"), 0);
            child.stream(In).unwrap().close();
            assert!(child.wait_for_termination(5000));
            assert_eq!(child.return_value(), 0);
        }
        "wait" => thread::sleep(Duration::from_secs(30)),
        "locale" => print!("{}", env::var("LC_ALL").unwrap()),
        _ => process::exit(2),
    }
}
