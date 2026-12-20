#[cfg(target_os = "windows")]
mod d3d11_backend;

pub trait GpuGlassBackend {
    fn upload_bg(&self, bg_src: &[u32]);
    fn render_pill(
        &self,
        pitch_norm: f32,
        yaw_norm: f32,
        orbit: f32,
        bg_luma: f32,
        disable_refraction: bool,
        dst_pixels: &mut [u32],
    );
}

/// Cross-platform WGSL compute shader equivalent to the Windows HLSL shader,
/// ready for `wgpu` on Windows (DX12/Vulkan), macOS (Metal), and Linux (Vulkan).
#[allow(dead_code)]
pub const PILL_WGSL_SHADER: &str = r#"
struct Params {
    pill_w: u32,
    pill_h: u32,
    ss: u32,
    bg_w: u32,
    bg_h: u32,
    bg_pad: u32,
    canvas_w: u32,
    canvas_h: u32,
    pitch_norm: f32,
    yaw_norm: f32,
    orbit: f32,
    bg_luma: f32,
    disable_refraction: u32,
    _p0: u32,
    _p1: u32,
    _p2: u32,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> bg_buf: array<u32>;
@group(0) @binding(2) var<storage, read_write> out_buf: array<u32>;

fn unpack_rgb(c: u32) -> vec3<f32> {
    return vec3<f32>(f32((c >> 16u) & 0xFFu), f32((c >> 8u) & 0xFFu), f32(c & 0xFFu));
}

fn sample_bg(fx_pos: f32, fy_pos: f32) -> vec3<f32> {
    let w = i32(params.bg_w);
    let h = i32(params.bg_h);
    let x0 = clamp(i32(floor(fx_pos)), 0, w - 1);
    let y0 = clamp(i32(floor(fy_pos)), 0, h - 1);
    let x1 = min(x0 + 1, w - 1);
    let y1 = min(y0 + 1, h - 1);
    let fx = clamp(fx_pos - f32(x0), 0.0, 1.0);
    let fy = clamp(fy_pos - f32(y0), 0.0, 1.0);

    let c00 = unpack_rgb(bg_buf[y0 * w + x0]);
    let c10 = unpack_rgb(bg_buf[y0 * w + x1]);
    let c01 = unpack_rgb(bg_buf[y1 * w + x0]);
    let c11 = unpack_rgb(bg_buf[y1 * w + x1]);
    return mix(mix(c00, c10, fx), mix(c01, c11, fx), fy);
}

fn sample_blur_gpu(x: f32, y: f32) -> vec3<f32> {
    let taps = array<vec2<f32>, 12>(
        vec2<f32>(-2.2, 0.0), vec2<f32>(2.2, 0.0), vec2<f32>(0.0, -2.2), vec2<f32>(0.0, 2.2),
        vec2<f32>(-3.2, -3.2), vec2<f32>(3.2, -3.2), vec2<f32>(-3.2, 3.2), vec2<f32>(3.2, 3.2),
        vec2<f32>(-5.4, 0.0), vec2<f32>(5.4, 0.0), vec2<f32>(0.0, -4.6), vec2<f32>(0.0, 4.6)
    );
    var acc = sample_bg(x, y) * 1.4;
    var wsum = 1.4;
    for (var i = 0; i < 12; i = i + 1) {
        acc = acc + sample_bg(x + taps[i].x, y + taps[i].y);
        wsum = wsum + 1.0;
    }
    return acc / wsum;
}

fn sd_rounded_box(px: f32, py: f32, half_w: f32, half_h: f32, r: f32) -> f32 {
    let qx = abs(px) - (half_w - r);
    let qy = abs(py) - (half_h - r);
    return length(max(vec2<f32>(qx, qy), vec2<f32>(0.0))) + min(max(qx, qy), 0.0) - r;
}

@compute @workgroup_size(16, 8, 1)
fn main(@builtin(global_invocation_id) tid: vec3<u32>) {
    let w = params.pill_w * params.ss;
    let h = params.pill_h * params.ss;
    if tid.x >= w || tid.y >= h { return; }
    let idx = tid.y * w + tid.x;
    let inv_ss = 1.0 / f32(params.ss);
    let px = f32(tid.x) * inv_ss;
    let py = f32(tid.y) * inv_ss;
    let half_w = f32(params.pill_w) * 0.5;
    let half_h = f32(params.pill_h) * 0.5;
    let sd = sd_rounded_box(px - half_w, py - half_h, half_w - 1.5, half_h - 1.5, half_h - 1.5);
    if sd > 0.8 {
        out_buf[idx] = 0u;
        return;
    }
    let c = sample_blur_gpu(px, py);
    let edge_a = clamp(0.8 - sd, 0.0, 1.0);
    let ia = u32(clamp(round(edge_a * 183.0), 1.0, 255.0));
    let ir = u32(clamp(c.r, 0.0, 255.0));
    let ig = u32(clamp(c.g, 0.0, 255.0));
    let ib = u32(clamp(c.b, 0.0, 255.0));
    out_buf[idx] = (ia << 24u) | (ir << 16u) | (ig << 8u) | ib;
}
"#;

pub fn create_gpu_backend(
    pill_w: i32,
    pill_h: i32,
    ss: i32,
    bg_w: i32,
    bg_h: i32,
    bg_pad: i32,
    canvas_w: i32,
    canvas_h: i32,
) -> Option<Box<dyn GpuGlassBackend>> {
    #[cfg(target_os = "windows")]
    {
        return unsafe {
            d3d11_backend::D3D11GlassRenderer::new(
                pill_w, pill_h, ss, bg_w, bg_h, bg_pad, canvas_w, canvas_h,
            )
            .map(|r| Box::new(r) as Box<dyn GpuGlassBackend>)
        };
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (pill_w, pill_h, ss, bg_w, bg_h, bg_pad, canvas_w, canvas_h);
        None
    }
}
