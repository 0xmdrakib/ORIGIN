//! Bounded optimized-Rust CLI baseline. No external crates or timing output.
use std::{env, hint::black_box, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let admitted = args.len() == 2
        && match args[0].as_str() {
            "minimal" => args[1] == "0",
            "recurrence" => matches!(args[1].as_str(), "32" | "64" | "128"),
            "listcopy" => matches!(args[1].as_str(), "256" | "4096" | "32768"),
            _ => false,
        };
    if !admitted {
        eprintln!("usage: baseline <minimal|recurrence|listcopy> <admitted-size>");
        return ExitCode::from(2);
    }
    let size = black_box(args[1].parse::<usize>().expect("admitted integer"));
    match args[0].as_str() {
        "minimal" => println!("{}", black_box(42)),
        "recurrence" => {
            let mut value: i64 = black_box(1);
            let mut index = 0;
            while index < size {
                value = (value * 48271) % 2147483647;
                index += 1;
            }
            println!("{}", black_box(value));
        }
        "listcopy" => {
            let mut original = black_box((0..size).map(|index| index as i64).collect::<Vec<_>>());
            let copied = black_box(original.clone());
            black_box(&mut original)[0] = -1;
            println!("{}", black_box(copied.len()));
            println!("{}", black_box(copied[0]));
            println!("{}", black_box(copied[copied.len() - 1]));
            println!("{}", black_box(original[0]));
        }
        _ => unreachable!("admitted workload"),
    }
    ExitCode::SUCCESS
}
