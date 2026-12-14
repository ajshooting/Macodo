//! macodod — Macodo の収集デーモン兼 CLI。

mod cli;
mod collectors;
mod daemon;
mod logging;
mod sys;

use macodo_core::paths::Paths;
use std::path::PathBuf;

const USAGE: &str = "\
使い方: macodod [--data-dir DIR] [-v] <コマンド>

コマンド:
  run [--exit-after 秒]    収集デーモンとして動く（launchd から起動される想定）
  status                   デーモンとコレクターの状態
  stats [--today]          生涯累計（--today で今日の分）
  config [show|path]       設定の表示
  config set <ID> on|off   機能（コレクター）のオン/オフ
  config set <キー> <数値>  sample_interval_secs / flush_every_minutes /
                           retention.minute_days / retention.hour_days
  export [--table samples|dims|events] [--res 1m|1h|1d] [--format csv|json]
         [--from YYYY-MM-DD] [--to YYYY-MM-DD] [--out FILE]
  probe [ID ...]           DB に書かずに各コレクターを 3 秒動かして結果を表示
  permissions [--request]  入力監視の許可の状態（--request で許可を求めるダイアログを出す）
  debug ...                実機調査用（ioreport / ioreport-energy / smc / smc-list）
  version

データの場所: ~/Library/Application Support/Macodo/（MACODO_DATA_DIR か --data-dir で変更）
";

/// `--name value` / `--name=value` を取り除いて値を返す。
fn take_opt(args: &mut Vec<String>, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    if let Some(i) = args.iter().position(|a| a.starts_with(&prefix)) {
        return Some(args.remove(i)[prefix.len()..].to_string());
    }
    let i = args.iter().position(|a| a == name)?;
    args.remove(i);
    if i < args.len() { Some(args.remove(i)) } else { None }
}

fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    match args.iter().position(|a| a == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let data_dir = take_opt(&mut args, "--data-dir").map(PathBuf::from);
    let verbose = take_flag(&mut args, "--verbose") | take_flag(&mut args, "-v");
    let paths = Paths::new(data_dir);
    let cmd = if args.is_empty() { "help".to_string() } else { args.remove(0) };

    let result = match cmd.as_str() {
        "run" => {
            let exit_after = take_opt(&mut args, "--exit-after").and_then(|s| s.parse::<f64>().ok());
            // 他のスレッドを作る前にシグナルをブロックする
            let signals = sys::signals::install();
            logging::init(verbose);
            let main_loop = sys::runloop::main_handle();
            let sampler = std::thread::Builder::new()
                .name("sampler".into())
                .spawn(move || {
                    let r = daemon::run(daemon::Options { paths, exit_after }, signals);
                    main_loop.stop();
                    r
                })
                .expect("spawn sampler");
            sys::runloop::run_main();
            sampler.join().unwrap_or_else(|_| Err("sampler thread panicked".into()))
        }
        "status" => cli::status(&paths),
        "stats" => {
            let today = take_flag(&mut args, "--today");
            cli::stats(&paths, today)
        }
        "config" => cli::config(&paths, &args),
        "export" => cli::export(&paths, &args),
        "probe" => {
            logging::init(verbose);
            cli::probe(&paths, &args)
        }
        "debug" => cli::debug(&args),
        "permissions" => cli::permissions(&args),
        "version" | "--version" | "-V" => {
            println!("macodod {}", daemon::VERSION);
            Ok(())
        }
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(format!("不明なコマンド: {other}\n\n{USAGE}")),
    };
    if let Err(err) = result {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
