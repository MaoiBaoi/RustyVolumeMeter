use std::ffi::c_void;
use windows::core::s;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{ID3DBlob, D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_SRV_DIMENSION_BUFFER};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Buffer, ID3D11ComputeShader, ID3D11Device, ID3D11DeviceContext,
    ID3D11ShaderResourceView, ID3D11UnorderedAccessView, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_UNORDERED_ACCESS, D3D11_BUFFER_DESC, D3D11_BUFFER_SRV,
    D3D11_BUFFER_SRV_0, D3D11_BUFFER_SRV_1, D3D11_BUFFER_UAV, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_SINGLETHREADED, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, D3D11_SDK_VERSION, D3D11_SHADER_RESOURCE_VIEW_DESC,
    D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_UAV_DIMENSION_BUFFER,
    D3D11_UNORDERED_ACCESS_VIEW_DESC, D3D11_UNORDERED_ACCESS_VIEW_DESC_0, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING,
};

use super::GpuGlassBackend;

#[repr(C)]
#[derive(Clone, Copy)]
struct GpuParams {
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
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
}

const HLSL_SRC: &str = r#"
cbuffer Params : register(b0) {
    uint pill_w;
    uint pill_h;
    uint ss;
    uint bg_w;
    uint bg_h;
    uint bg_pad;
    uint canvas_w;
    uint canvas_h;
    float pitch_norm;
    float yaw_norm;
    float orbit;
    float bg_luma;
    uint disable_refraction;
    uint _p0;
    uint _p1;
    uint _p2;
};

StructuredBuffer<uint> bg_buf : register(t0);
RWStructuredBuffer<uint> out_buf : register(u0);

float3 unpack_rgb(uint c) {
    return float3(float((c >> 16) & 0xFF), float((c >> 8) & 0xFF), float(c & 0xFF));
}

float3 sample_bg(float fx_pos, float fy_pos) {
    int w = (int)bg_w;
    int h = (int)bg_h;
    int x0 = clamp((int)floor(fx_pos), 0, w - 1);
    int y0 = clamp((int)floor(fy_pos), 0, h - 1);
    int x1 = min(x0 + 1, w - 1);
    int y1 = min(y0 + 1, h - 1);
    float fx = saturate(fx_pos - (float)x0);
    float fy = saturate(fy_pos - (float)y0);

    float3 c00 = unpack_rgb(bg_buf[y0 * w + x0]);
    float3 c10 = unpack_rgb(bg_buf[y0 * w + x1]);
    float3 c01 = unpack_rgb(bg_buf[y1 * w + x0]);
    float3 c11 = unpack_rgb(bg_buf[y1 * w + x1]);

    return lerp(lerp(c00, c10, fx), lerp(c01, c11, fx), fy);
}

float3 sample_blur_gpu(float x, float y) {
    float3 acc = sample_bg(x, y) * 1.4;
    float wsum = 1.4;
    static const float2 taps[12] = {
        float2(-2.2, 0.0), float2(2.2, 0.0), float2(0.0, -2.2), float2(0.0, 2.2),
        float2(-3.2, -3.2), float2(3.2, -3.2), float2(-3.2, 3.2), float2(3.2, 3.2),
        float2(-5.4, 0.0), float2(5.4, 0.0), float2(0.0, -4.6), float2(0.0, 4.6)
    };
    [unroll]
    for (int i = 0; i < 12; ++i) {
        acc += sample_bg(x + taps[i].x, y + taps[i].y);
        wsum += 1.0;
    }
    return acc / wsum;
}

float sd_rounded_box(float px, float py, float half_w, float half_h, float r) {
    float qx = abs(px) - (half_w - r);
    float qy = abs(py) - (half_h - r);
    return length(max(float2(qx, qy), 0.0)) + min(max(qx, qy), 0.0) - r;
}

float2 rounded_box_grad(float px, float py, float half_w, float half_h, float r) {
    float e = 0.25;
    float dx = sd_rounded_box(px + e, py, half_w, half_h, r) - sd_rounded_box(px - e, py, half_w, half_h, r);
    float dy = sd_rounded_box(px, py + e, half_w, half_h, r) - sd_rounded_box(px, py - e, half_w, half_h, r);
    float len = sqrt(dx * dx + dy * dy);
    return len > 1e-4 ? float2(dx / len, dy / len) : float2(0.0, 0.0);
}

float3 caustic_spectrum(float phase) {
    float r = 0.62 + 0.36 * cos(phase - 0.15);
    float g = 0.60 + 0.36 * cos(phase - 1.95);
    float b = 0.68 + 0.30 * cos(phase - 3.65);
    float lum = 0.299 * r + 0.587 * g + 0.114 * b;
    return float3(
        max(lum + (r - lum) * 1.25, 0.0),
        max(lum + (g - lum) * 1.25, 0.0),
        max(lum + (b - lum) * 1.25, 0.0)
    );
}

[numthreads(16, 8, 1)]
void CSMain(uint3 tid : SV_DispatchThreadID) {
    uint w = pill_w * ss;
    uint h = pill_h * ss;
    if (tid.x >= w || tid.y >= h) return;

    uint idx = tid.y * w + tid.x;
    float inv_ss = 1.0 / (float)ss;
    float px = (float)tid.x * inv_ss;
    float py = (float)tid.y * inv_ss;
    float half_w = (float)pill_w * 0.5;
    float half_h = (float)pill_h * 0.5;
    float lx = px - half_w;
    float ly = py - half_h;

    float sd = sd_rounded_box(lx, ly, half_w - 1.5, half_h - 1.5, half_h - 1.5);
    if (sd > 0.8) {
        out_buf[idx] = 0;
        return;
    }

    float edge_alpha = saturate(0.8 - sd);
    float depth = max(-sd, 0.0);
    float2 n = rounded_box_grad(lx, ly, half_w - 1.5, half_h - 1.5, half_h - 1.5);

    float t = max(1.0 - depth / 10.5, 0.0);
    float lens_curve = t * t * (3.0 - 2.0 * t);

    float bg_ox = (float)bg_pad + ((float)canvas_w - (float)pill_w) * 0.5;
    float bg_oy = (float)bg_pad + ((float)canvas_h - (float)pill_h) * 0.5;
    float bend = disable_refraction != 0 ? 0.0 : lens_curve * 10.2;
    float disp = disable_refraction != 0 ? 0.0 : lens_curve * 1.65;
    float clarity = disable_refraction != 0 ? 0.14 : (0.22 + lens_curve * 0.74);

    float sx = bg_ox + px - n.x * bend;
    float sy = bg_oy + py - n.y * bend;

    float3 blur_c = sample_blur_gpu(sx, sy);
    float3 rgb;
    if (disp <= 0.001) {
        float3 sharp_c = sample_bg(sx, sy);
        rgb = lerp(blur_c, sharp_c, clarity);
    } else {
        float sr = sample_bg(sx + n.x * disp, sy + n.y * disp).r;
        float sg = sample_bg(sx, sy).g;
        float sb = sample_bg(sx - n.x * disp, sy - n.y * disp).b;
        rgb = lerp(blur_c, float3(sr, sg, sb), clarity);
    }

    float lum = dot(rgb, float3(0.299, 0.587, 0.114));
    rgb = lum + (rgb - lum) * 1.15;

    bool light_bg = bg_luma > 0.52;
    if (light_bg) {
        float frost = 0.060 * (1.0 - lens_curve * 0.55);
        rgb = lerp(rgb, float3(255.0, 255.0, 255.0), frost);
    } else {
        float frost = 0.115 - lens_curve * 0.068;
        rgb = lerp(rgb, float3(14.0, 16.0, 24.0), frost);
    }

    float theta = atan2(ly, lx * 0.20);
    float orb = theta - orbit;
    float u2 = 0.5 + 0.5 * cos(2.0 * orb);
    float u1 = 0.5 + 0.5 * cos(orb);
    float dual_lobe = u2 * (0.62 + 0.38 * u2);
    float primary_lobe = u1 * (0.62 + 0.38 * u1);

    float spec_t = 2.0 * orb + lx * 0.014;
    float3 spec_c = float3(1.0, 1.0, 1.0);

    if (disable_refraction == 0) {
        float wave1 = sin(orb * 2.0 + depth * 0.24);
        float wave2 = cos(orb * 3.0 - ly * 0.12);
        float cf = (wave1 + wave2) * 0.5;
        float ridge = cf > 0.0 ? cf * (0.62 + 0.38 * cf) : 0.0;
        float zone = (0.36 + 0.64 * lens_curve) * (0.44 + 0.56 * dual_lobe);
        spec_c = caustic_spectrum(spec_t + cf * 1.35);

        float tilt_mag = max(abs(pitch_norm), abs(yaw_norm));
        float c_scale = (light_bg ? 34.0 : 56.0) * (0.78 + tilt_mag * 0.45);
        rgb += spec_c * (ridge * zone * c_scale);

        if (cf > 0.05 && lens_curve > 0.02) {
            float c2 = cf * cf;
            float hot = (c2 * c2) * lens_curve * (0.55 + 0.45 * dual_lobe) * (light_bg ? 52.0 : 86.0);
            rgb += hot;
        }
    }

    if (depth < 3.2) {
        float base_diag = pow(0.5 + 0.5 * cos(2.0 * (theta - 0.65)), 2.2);
        float corner = dual_lobe * 0.72 + primary_lobe * 0.22 + base_diag * 0.24;
        float d_rim = (depth - 0.55) / 0.65;
        float rim_mask = exp(-(d_rim * d_rim));
        float rim_boost = rim_mask * (0.18 + corner) * (light_bg ? 125.0 : 148.0);
        float3 tint = disable_refraction != 0 ? float3(0.95, 0.97, 1.0) : (float3(0.86, 0.88, 0.90) + float3(0.24, 0.20, 0.24) * spec_c);
        rgb += tint * rim_boost;
    }

    static const float bayer[16] = {
        -0.46875, 0.03125, -0.34375, 0.15625,
         0.28125, -0.21875, 0.40625, -0.09375,
        -0.28125, 0.21875, -0.40625, 0.09375,
         0.46875, -0.03125, 0.34375, -0.15625
    };
    float dither = bayer[((tid.y & 3) << 2) | (tid.x & 3)];
    uint3 irgb = (uint3)clamp(floor(rgb + dither + 0.5), 0.0, 255.0);
    uint ia = (uint)clamp(round(edge_alpha * 183.0), 1.0, 255.0);
    out_buf[idx] = (ia << 24) | (irgb.r << 16) | (irgb.g << 8) | irgb.b;
}
"#;

pub struct D3D11GlassRenderer {
    #[allow(dead_code)]
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    shader: ID3D11ComputeShader,
    cbuf: ID3D11Buffer,
    #[allow(dead_code)]
    bg_buf: ID3D11Buffer,
    bg_srv: ID3D11ShaderResourceView,
    out_buf: ID3D11Buffer,
    out_uav: ID3D11UnorderedAccessView,
    staging_buf: ID3D11Buffer,
    pill_w: i32,
    pill_h: i32,
    ss: i32,
    bg_w: i32,
    bg_h: i32,
    bg_pad: i32,
    canvas_w: i32,
    canvas_h: i32,
}

impl D3D11GlassRenderer {
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn new(
        pill_w: i32,
        pill_h: i32,
        ss: i32,
        bg_w: i32,
        bg_h: i32,
        bg_pad: i32,
        canvas_w: i32,
        canvas_h: i32,
    ) -> Option<Self> {
        let mut device: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        let levels = [D3D_FEATURE_LEVEL_11_0];
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_SINGLETHREADED,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut ctx),
        )
        .ok()?;
        let device = device?;
        let ctx = ctx?;

        let mut blob: Option<ID3DBlob> = None;
        D3DCompile(
            HLSL_SRC.as_ptr() as *const c_void,
            HLSL_SRC.len(),
            s!("pill_cs.hlsl"),
            None,
            None,
            s!("CSMain"),
            s!("cs_5_0"),
            0,
            0,
            &mut blob,
            None,
        )
        .ok()?;
        let blob = blob?;
        let code = std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize());
        let mut shader: Option<ID3D11ComputeShader> = None;
        device.CreateComputeShader(code, None, Some(&mut shader)).ok()?;
        let shader = shader?;

        let cbuf_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<GpuParams>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cbuf: Option<ID3D11Buffer> = None;
        device.CreateBuffer(&cbuf_desc, None, Some(&mut cbuf)).ok()?;
        let cbuf = cbuf?;

        let bg_count = (bg_w * bg_h) as u32;
        let bg_desc = D3D11_BUFFER_DESC {
            ByteWidth: bg_count * 4,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
            StructureByteStride: 4,
            ..Default::default()
        };
        let mut bg_buf: Option<ID3D11Buffer> = None;
        device.CreateBuffer(&bg_desc, None, Some(&mut bg_buf)).ok()?;
        let bg_buf = bg_buf?;

        let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: Default::default(),
            ViewDimension: D3D_SRV_DIMENSION_BUFFER,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D11_BUFFER_SRV {
                    Anonymous1: D3D11_BUFFER_SRV_0 { FirstElement: 0 },
                    Anonymous2: D3D11_BUFFER_SRV_1 { NumElements: bg_count },
                },
            },
        };
        let mut bg_srv: Option<ID3D11ShaderResourceView> = None;
        device
            .CreateShaderResourceView(&bg_buf, Some(&srv_desc), Some(&mut bg_srv))
            .ok()?;
        let bg_srv = bg_srv?;

        let out_count = (pill_w * ss * pill_h * ss) as u32;
        let out_desc = D3D11_BUFFER_DESC {
            ByteWidth: out_count * 4,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
            StructureByteStride: 4,
            ..Default::default()
        };
        let mut out_buf: Option<ID3D11Buffer> = None;
        device.CreateBuffer(&out_desc, None, Some(&mut out_buf)).ok()?;
        let out_buf = out_buf?;

        let uav_desc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
            Format: Default::default(),
            ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
            Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D11_BUFFER_UAV {
                    FirstElement: 0,
                    NumElements: out_count,
                    Flags: 0,
                },
            },
        };
        let mut out_uav: Option<ID3D11UnorderedAccessView> = None;
        device
            .CreateUnorderedAccessView(&out_buf, Some(&uav_desc), Some(&mut out_uav))
            .ok()?;
        let out_uav = out_uav?;

        let stg_desc = D3D11_BUFFER_DESC {
            ByteWidth: out_count * 4,
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut staging_buf: Option<ID3D11Buffer> = None;
        device.CreateBuffer(&stg_desc, None, Some(&mut staging_buf)).ok()?;
        let staging_buf = staging_buf?;

        Some(Self {
            device,
            ctx,
            shader,
            cbuf,
            bg_buf,
            bg_srv,
            out_buf,
            out_uav,
            staging_buf,
            pill_w,
            pill_h,
            ss,
            bg_w,
            bg_h,
            bg_pad,
            canvas_w,
            canvas_h,
        })
    }
}

impl GpuGlassBackend for D3D11GlassRenderer {
    fn upload_bg(&self, bg_src: &[u32]) {
        unsafe {
            self.ctx.UpdateSubresource(
                &self.bg_buf,
                0,
                None,
                bg_src.as_ptr() as *const c_void,
                0,
                0,
            );
        }
    }

    fn render_pill(
        &self,
        pitch_norm: f32,
        yaw_norm: f32,
        orbit: f32,
        bg_luma: f32,
        disable_refraction: bool,
        dst_pixels: &mut [u32],
    ) {
        unsafe {
            let params = GpuParams {
                pill_w: self.pill_w as u32,
                pill_h: self.pill_h as u32,
                ss: self.ss as u32,
                bg_w: self.bg_w as u32,
                bg_h: self.bg_h as u32,
                bg_pad: self.bg_pad as u32,
                canvas_w: self.canvas_w as u32,
                canvas_h: self.canvas_h as u32,
                pitch_norm,
                yaw_norm,
                orbit,
                bg_luma,
                disable_refraction: if disable_refraction { 1 } else { 0 },
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
            self.ctx.UpdateSubresource(
                &self.cbuf,
                0,
                None,
                &params as *const GpuParams as *const c_void,
                0,
                0,
            );

            let srvs = [Some(self.bg_srv.clone())];
            let uavs = [Some(self.out_uav.clone())];
            let cbs = [Some(self.cbuf.clone())];
            self.ctx.CSSetShader(&self.shader, None);
            self.ctx.CSSetConstantBuffers(0, Some(&cbs));
            self.ctx.CSSetShaderResources(0, Some(&srvs));
            self.ctx.CSSetUnorderedAccessViews(0, 1, Some(uavs.as_ptr()), None);

            let gx = ((self.pill_w * self.ss + 15) / 16) as u32;
            let gy = ((self.pill_h * self.ss + 7) / 8) as u32;
            self.ctx.Dispatch(gx, gy, 1);

            let empty_uav: [Option<ID3D11UnorderedAccessView>; 1] = [None];
            self.ctx.CSSetUnorderedAccessViews(0, 1, Some(empty_uav.as_ptr()), None);

            self.ctx.CopyResource(&self.staging_buf, &self.out_buf);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self.ctx.Map(&self.staging_buf, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).is_ok() {
                let slice = std::slice::from_raw_parts(mapped.pData as *const u32, dst_pixels.len());
                dst_pixels.copy_from_slice(slice);
                self.ctx.Unmap(&self.staging_buf, 0);
            }
        }
    }
}
