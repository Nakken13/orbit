//! Measures the memory floor of an empty native window.
use eframe::egui;
struct A(std::time::Instant);
impl eframe::App for A {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        ui.label("x");
        if self.0.elapsed().as_secs() >= 4 {
            let u = orbit::platform::process::own_usage();
            println!("private {} MB, working set {} MB, cpu {} ms", u.private_bytes >> 20, u.working_set >> 20, u.cpu_time / 10_000);
            std::process::exit(0);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    }
}
fn main() {
    let o = eframe::NativeOptions { multisampling: 0, depth_buffer: 0, stencil_buffer: 0, ..Default::default() };
    eframe::run_native("b", o, Box::new(|cc| {
        use eframe::glow::HasContext;
        let gl = cc.gl.as_ref().unwrap();
        // SAFETY: plain string queries on the current context.
        unsafe { println!("{} | {}", gl.get_parameter_string(eframe::glow::RENDERER), gl.get_parameter_string(eframe::glow::VERSION)) };
        Ok(Box::new(A(std::time::Instant::now())))
    })).unwrap();
}
