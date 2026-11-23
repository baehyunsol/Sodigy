use super::{Runner, ScenarioInfo};
use std::time::Instant;

pub fn info() -> ScenarioInfo {
    ScenarioInfo {
        name: String::from("sleep"),
        description: Some(String::from("It checks if `std.time.sleep` actually sleeps.")),
    }
}

pub fn run(root: &str, sodigy_path: &str, dump_output: bool) -> Result<(), String> {
    let mut runner = Runner::init(root, sodigy_path, dump_output);
    runner.run(&["new", "sleep"])?;
    runner.chdir("sleep")?;

    for sleep in [5000.0f64, 10000.0, 15000.0, 5000.0] {
        runner.write_string("src/lib.sdg", &format!("#[entry]proc main() = std.time.sleep({:.3});", sleep / 1000.0))?;
        runner.run(&["build", "--release", "--emit=bytecode", "-o=sleep.sdgb"])?;

        let started_at = Instant::now();
        runner.run(&["interpret", "sleep.sdgb"])?;
        let elapsed = Instant::now().duration_since(started_at).as_millis() as f64;

        if elapsed < sleep - 500.0 {
            return Err(format!("The program's supposed to sleep for {} seconds, but it finished too quickly!", sleep / 1000.0));
        }

        if elapsed > sleep + 500.0 {
            return Err(format!("The program's supposed to sleep for {} seconds, but it took too long!", sleep / 1000.0));
        }
    }

    runner.clean()?;
    Ok(())
}

