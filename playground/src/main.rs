use playground::Backend;

fn main() {
    let backend = Backend::new(
        /* sodigy_bin: */ todo!(),
        /* session_dir: */ todo!(),
        /* project_dir: */ todo!(),
        /* timeout: */ 10.0,
    ).unwrap();
    backend.run().unwrap();
}

