use ctf_crt::*;
fn main() {
    let (sw, sh, dw, dh) = (640usize, 480usize, 1920usize, 1080usize);
    let src: Vec<u32> = (0..sw * sh).map(|i| 0xFF00_0000 | (i as u32).wrapping_mul(2654435761) >> 8).collect();
    let mut dst = vec![0u32; dw * dh];
    for f in Filter::ALL {
        for threads in [1usize, 4] {
            let crt = DisplaySettings { filter: f, integer_scale: false, threads }.to_crt();
            let t = std::time::Instant::now();
            for _ in 0..10 { crt.render(&mut dst, dw, dh, &src, sw, sh); }
            println!("{:<12} threads={threads}: {:.1} ms/frame", f.label(), t.elapsed().as_secs_f64() * 100.0);
        }
    }
}
