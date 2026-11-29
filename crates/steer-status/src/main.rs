use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut home: Option<PathBuf> = None;
    let mut rest: Vec<String> = Vec::new();
    while let Some(a) = args.next() {
        if a == "--home" {
            home = args.next().map(PathBuf::from);
        } else {
            rest.push(a);
        }
    }
    let agent = match rest.as_slice() {
        [cmd, agent] if cmd == "statusline" => agent.as_str(),
        [agent] => agent.as_str(),
        _ => "",
    };
    let app_dir = home.unwrap_or_else(steer_status::default_app_dir);
    println!("{}", steer_status::run_statusline(&app_dir, agent));
}
