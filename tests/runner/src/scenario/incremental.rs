use super::{Runner, ScenarioInfo};
use std::collections::HashMap;
use std::time::Instant;

pub fn info() -> ScenarioInfo {
    ScenarioInfo {
        name: String::from("incremental"),
        description: Some(String::from("It creates a project with multiple files and builds the project multiple times with editing the files.")),
    }
}

pub fn run(root: &str, sodigy_path: &str, dump_output: bool) -> Result<(), String> {
    let mut runner = Runner::init(root, sodigy_path, dump_output);
    runner.run(&["new", "incremental"])?;
    runner.chdir("incremental")?;

    // * src/
    // |
    // *-- src/mod_0/
    // |   |
    // |   *-- src/mod_0/mod_0.sdg: x0, x1
    // |   |
    // |   *-- src/mod_0/mod_1.sdg: x2, x3
    // |
    // *-- src/mod_1/
    // |   |
    // |   *-- src/mod_1/mod_0.sdg: x4, x5
    // |   |
    // |   *-- src/mod_1/mod_1.sdg: x6, x7
    // |
    // *-- src/mod_0.sdg: x8, x9
    // |
    // *-- src/mod_1.sdg: x10, x11

    // It creates files according to this map.
    // The map is changed and the project is re-built over-and-over.
    // Since the changes are incremental, the re-buildings can test incremental compilations.
    let file_contents: HashMap<&str, ([&str; 2], Option<[&str; 2]>)> = vec![
        ("src/mod_0/mod_0.sdg", (["x0", "x1"], None)),
        ("src/mod_0/mod_1.sdg", (["x2", "x3"], None)),
        ("src/mod_1/mod_0.sdg", (["x4", "x5"], None)),
        ("src/mod_1/mod_1.sdg", (["x6", "x7"], None)),
        ("src/mod_0.sdg", (["x8", "x9"], Some(["mod_0", "mod_1"]))),
        ("src/mod_1.sdg", (["x10", "x11"], Some(["mod_0", "mod_1"]))),
    ].into_iter().collect();
    let mut values: HashMap<&str, usize> = vec![
        ("x0", 1),
        ("x1", 2),
        ("x2", 3),
        ("x3", 4),
        ("x4", 5),
        ("x5", 6),
        ("x6", 7),
        ("x7", 8),
        ("x8", 9),
        ("x9", 10),
        ("x10", 11),
        ("x11", 12),
    ].into_iter().collect();

    let changes = vec![
        ("x8", 900),
        ("x7", 800),
        ("x0", 100),
        ("x2", 300),
        ("x10", 1100),
        ("x10", 11),
        ("x11", 1200),
        ("x10", 1100),
        ("x1", 200),
        ("x3", 400),
        ("x5", 600),
        ("x4", 500),
    ];

    for (ch_name, ch_val) in changes.iter() {
        runner.write_string("src/lib.sdg", r#"
mod mod_0;
mod mod_1;
#[entry]
ndet proc main() = std.io.print(f"---{
    mod_0.mod_0.x0() +
    mod_0.mod_0.x1() +
    mod_0.mod_1.x2() +
    mod_0.mod_1.x3() +
    mod_1.mod_0.x4() +
    mod_1.mod_0.x5() +
    mod_1.mod_1.x6() +
    mod_1.mod_1.x7() +
    mod_0.x8() +
    mod_0.x9() +
    mod_1.x10() +
    mod_1.x11()
}---");"#)?;

        for (path, (value_names, modules)) in file_contents.iter() {
            runner.write_string(path, &create_file(modules, value_names, &values))?;
        }

        let output = runner.run(&["run", "--backend=interpret"])?;
        let answer = format!("---{}---", values.values().map(|v| *v).sum::<usize>());
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();

        if !stdout.contains(&answer) {
            return Err(format!("answer: {answer}\nstdout: {stdout}"));
        }

        values.insert(*ch_name, *ch_val);
    }

    runner.clean()?;
    Ok(())
}

fn create_file(modules: &Option<[&str; 2]>, value_names: &[&str; 2], values: &HashMap<&str, usize>) -> String {
    let modules = if let Some(modules) = modules {
        format!("mod {};\nmod {};", modules[0], modules[1])
    } else {
        String::new()
    };
    let f1 = value_names[0];
    let v1 = values.get(f1).unwrap();
    let f2 = value_names[1];
    let v2 = values.get(f2).unwrap();

    format!(r#"
{modules}
fn {f1}() -> Int = {v1};
fn {f2}() -> Int = {v2};
"#)
}

