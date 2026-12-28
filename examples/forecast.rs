fn main() -> Result<(), String> {
    let mut totals = [0u64; 6];
    for path in std::env::args().skip(1) {
        let report = tetrisbot::arena::forecast_errors(
            &std::fs::read_to_string(path).map_err(|e| e.to_string())?,
        )?;
        for (i, n) in totals.iter_mut().enumerate() {
            *n += report["totals"][i].as_u64().unwrap();
        }
    }
    let [n, zero, old, new, t1, t2] = totals;
    if n == 0 {
        return Err("需要至少三手回放".into());
    }
    let mean = |x: u64| x as f64 / n as f64;
    println!(
        "{}",
        serde_json::json!({"windows":n,"zero":mean(zero),"old":mean(old),"coach":mean(new),"old_per_lock":mean(t1)/3.,"coach_per_lock":mean(t2)/3.})
    );
    Ok(())
}
