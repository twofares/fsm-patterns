fn main() {
    print!(
        "{}",
        fsm_patterns_rust::demo_text()
            .expect("broken policy: traffic light automatic drain failed")
    );
}
