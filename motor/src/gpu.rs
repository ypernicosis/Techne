//! The GPU engine (Metal through wgpu): fluid, volume, character, composite.
//!
//! The CPU path stays for the film exporter; this is the real-time one.

use std::collections::HashMap;

use wgpu::util::DeviceExt;

use crate::fluid::Fluid;
use crate::gltf::{Anim, Glb};
use crate::math::{v3, M4, V3};
use crate::render::{model_matrix, Look};
use crate::shaders;
use bytemuck;

pub const FLUID_N: usize = 160;
pub const VOL_X: usize = 96;
pub const VOL_Y: usize = 32;
pub const VOL_Z: usize = 96;

fn m4_to_wgsl(m: &M4) -> [[f32; 4]; 4] {
    [[m.m[0], m.m[4], m.m[8], m.m[12]],
     [m.m[1], m.m[5], m.m[9], m.m[13]],
     [m.m[2], m.m[6], m.m[10], m.m[14]],
     [m.m[3], m.m[7], m.m[11], m.m[15]]]
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FluidParams {
    dt: f32,
    w: u32,
    h: u32,
    visc: f32,
    stir: f32,
    time: f32,
    pad0: f32,
    pad1: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VolParams {
    nx: u32,
    ny: u32,
    nz: u32,
    frame: u32,
    minx: f32,
    miny: f32,
    minz: f32,
    time: f32,
    sizex: f32,
    sizey: f32,
    sizez: f32,
    fog_h: f32,
    span: f32,
    windx: f32,
    windz: f32,
    stir: f32,
    sunx: f32,
    suny: f32,
    sunz: f32,
    pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CamUniform {
    eye: [f32; 4],
    target: [f32; 4],
    sun: [f32; 4],
    sun_color: [f32; 4],
    sky: [f32; 4],
    ground: [f32; 4],
    misc: [f32; 4],
    misc2: [f32; 4],
    vol: [f32; 4],
    vol2: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CharUniform {
    vp: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    sun: [f32; 4],
    joints: [[[f32; 4]; 4]; 32],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ShadowUniform {
    vp: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    joints: [[[f32; 4]; 4]; 32],
}

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub width: usize,
    pub height: usize,

    fluid_pipes: std::collections::HashMap<&'static str, wgpu::ComputePipeline>,
    fluid_layout: wgpu::BindGroupLayout,
    fluid_uniform: wgpu::Buffer,
    fluid_src: wgpu::Buffer,
    bufs: [wgpu::Buffer; 7], // u, v, d, u2, v2, d2, aux
    fluid_bg: [wgpu::BindGroup; 2],
    pres: [wgpu::Buffer; 2],

    vol_pipe_build: wgpu::ComputePipeline,
    vol_pipe_light: wgpu::ComputePipeline,
    vol_bg_build: wgpu::BindGroup,
    vol_bg_light: wgpu::BindGroup,
    vol_uniform: wgpu::Buffer,
    vol_light_uniform: wgpu::Buffer,
    dens_tex: wgpu::Texture,
    vis_tex: wgpu::Texture,
    dens_view: wgpu::TextureView,
    vis_view: wgpu::TextureView,

    comp_pipe: wgpu::RenderPipeline,
    comp_bg: wgpu::BindGroup,
    comp_layout: wgpu::BindGroupLayout,
    cam_uniform: wgpu::Buffer,
    light_vp_uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    char_col: wgpu::Texture,
    char_dep: wgpu::Texture,
    char_col_view: wgpu::TextureView,
    char_dep_view: wgpu::TextureView,
    shadow_tex: wgpu::Texture,
    shadow_view: wgpu::TextureView,
    out_tex: wgpu::Texture,
    out_view: wgpu::TextureView,
    read_buf: wgpu::Buffer,
    read_px: usize,

}

impl Gpu {
    pub fn new(width: usize, height: usize) -> Option<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL | wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))?;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("motor"),
                required_features: wgpu::Features::empty(),
                required_limits: {
                    let mut l = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
                    l.max_storage_buffers_per_shader_stage = 16;
                    l
                },
            },
            None,
        ))
        .ok()?;

        let fsz = FLUID_N * FLUID_N;
        let mut mk = |label: &str, size: usize, read: bool| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: (size * 4) as u64,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | if read { wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::MAP_READ } else { wgpu::BufferUsages::empty() },
                mapped_at_creation: false,
            })
        };
        let u = mk("u", fsz, false);
        let v = mk("v", fsz, false);
        let d = mk("d", fsz, false);
        let u2 = mk("u2", fsz, false);
        let v2 = mk("v2", fsz, false);
        let d2 = mk("d2", fsz, false);
        let aux = mk("aux", fsz, false);
        let bufs = [u, v, d, u2, v2, d2, aux];

        let fluid_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fluid"),
            source: wgpu::ShaderSource::Wgsl(shaders::FLUID.into()),
        });
        let fluid_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fluid"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 5, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 6, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 7, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 8, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 9, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 10, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let fluid_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fluid"),
            bind_group_layouts: &[&fluid_layout],
            push_constant_ranges: &[],
        });
        let mk_pipe = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&fluid_pl),
                module: &fluid_shader,
                entry_point: entry,
                compilation_options: Default::default(),
            })
        };
        // all the entry points share one pipeline layout; the shader names differ
        let mut fluid_pipes: std::collections::HashMap<&'static str, wgpu::ComputePipeline> = std::collections::HashMap::new();
        for e in ["advect_vel", "diverge", "jacobi", "subtract", "advect_dens", "copy_dens", "source"] {
            fluid_pipes.insert(e, mk_pipe(e));
        }

        let fluid_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fluid-u"),
            size: std::mem::size_of::<FluidParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_src = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fluid-src"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let pres_a = device.create_buffer(&wgpu::BufferDescriptor { label: Some("pa"), size: (fsz * 4) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let pres_b = device.create_buffer(&wgpu::BufferDescriptor { label: Some("pb"), size: (fsz * 4) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let fluid_bg0 = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fluid-bg"),
            layout: &fluid_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: fluid_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: bufs[0].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: bufs[1].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: bufs[2].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: bufs[3].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: bufs[4].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 6, resource: bufs[5].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 7, resource: bufs[6].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: pres_a.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 9, resource: pres_b.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 10, resource: fluid_src.as_entire_binding() },
            ],
        });
        let fluid_bg = [
            fluid_bg0,
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fluid-bg-b"),
                layout: &fluid_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: fluid_uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: bufs[0].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: bufs[1].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: bufs[2].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: bufs[3].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 5, resource: bufs[4].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 6, resource: bufs[5].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 7, resource: bufs[6].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 8, resource: pres_b.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 9, resource: pres_a.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 10, resource: fluid_src.as_entire_binding() },
                ],
            }),
        ];
        let pres = [pres_a, pres_b];

        // ---- volume ---------------------------------------------------------
        let vol_size = wgpu::Extent3d { width: VOL_X as u32, height: VOL_Y as u32, depth_or_array_layers: VOL_Z as u32 };
        let mk3d = |label: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: vol_size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let dens_tex = mk3d("dens");
        let vis_tex = mk3d("vis");
        let dens_view = dens_tex.create_view(&Default::default());
        let vis_view = vis_tex.create_view(&Default::default());

        let vol_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vol"),
            size: std::mem::size_of::<VolParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let vol_light_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vol-light"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let vol_dens_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("vol-dens"), source: wgpu::ShaderSource::Wgsl(shaders::VOLUME_DENS.into()) });
        let vol_light_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("vol-light"), source: wgpu::ShaderSource::Wgsl(shaders::VOLUME_LIGHT.into()) });
        let dens_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vol-dens"),
                entries: &[
                    wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                    wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                    wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: wgpu::TextureFormat::Rgba8Unorm, view_dimension: wgpu::TextureViewDimension::D3 }, count: None },
                ],
        });
        let dens_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vol-dens"),
            bind_group_layouts: &[&dens_bgl],
            push_constant_ranges: &[],
        });
        let light_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vol-light"),
                entries: &[
                    wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                    wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None },
                    wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: wgpu::TextureFormat::Rgba8Unorm, view_dimension: wgpu::TextureViewDimension::D3 }, count: None },
                    wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                ],
        });
        let light_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vol-light"),
            bind_group_layouts: &[&light_bgl],
            push_constant_ranges: &[],
        });
        let vol_pipe_build = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("vol-dens"),
            layout: Some(&dens_pl),
            module: &vol_dens_mod,
            entry_point: "build",
            compilation_options: Default::default(),
        });
        let vol_pipe_light = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("vol-light"),
            layout: Some(&light_pl),
            module: &vol_light_mod,
            entry_point: "light_pass",
            compilation_options: Default::default(),
        });
        let vol_bg_build = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vol-b"),
            layout: &dens_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: vol_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: bufs[2].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&dens_view) },
            ],
        });
        let vol_bg_light = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vol-l"),
            layout: &light_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: vol_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&dens_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&vis_view) },
                wgpu::BindGroupEntry { binding: 3, resource: vol_light_uniform.as_entire_binding() },
            ],
        });

        // ---- composite ------------------------------------------------------
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("lin"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let char_size = wgpu::Extent3d { width: width as u32, height: height as u32, depth_or_array_layers: 1 };
        let char_col = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("char-col"),
            size: char_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let char_dep = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("char-dep"),
            size: char_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let char_col_view = char_col.create_view(&Default::default());
        let char_dep_view = char_dep.create_view(&Default::default());
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow"),
            size: wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&Default::default());
        let out_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("out"),
            size: char_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let out_view = out_tex.create_view(&Default::default());
        let read_px = width * height;
        let read_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read"),
            size: (read_px * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let cam_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cam"),
            size: std::mem::size_of::<CamUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let light_vp_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light-vp"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let comp_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("comp"), source: wgpu::ShaderSource::Wgsl(shaders::COMPOSITE.into()) });
        let comp_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("comp"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 5, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 6, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 7, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let comp_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("comp"), bind_group_layouts: &[&comp_layout], push_constant_ranges: &[] });
        let comp_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("comp"),
            layout: Some(&comp_pl),
            vertex: wgpu::VertexState { module: &comp_mod, entry_point: "vs", compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState { module: &comp_mod, entry_point: "fs", compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba8Unorm, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let comp_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("comp"),
            layout: &comp_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: cam_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&dens_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&vis_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&char_col_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&char_dep_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                wgpu::BindGroupEntry { binding: 7, resource: light_vp_uniform.as_entire_binding() },
            ],
        });

        let mut g = Gpu {
            device, queue, width, height,
            fluid_pipes, fluid_layout, fluid_uniform, fluid_src, bufs, fluid_bg, pres,
            vol_pipe_build, vol_pipe_light, vol_bg_build, vol_bg_light, vol_uniform, vol_light_uniform,
            dens_tex, vis_tex, dens_view, vis_view,
            comp_pipe, comp_bg, comp_layout, cam_uniform, light_vp_uniform, sampler,
            char_col, char_dep, char_col_view, char_dep_view, shadow_tex, shadow_view, out_tex, out_view,
            read_buf, read_px,
            
        };
        let _ = g.fluid_layout;
        Some(g)
    }
}

impl Gpu {
    fn dispatch(&self, enc: &mut wgpu::CommandEncoder, entry: &str, bg: usize, x: u32, y: u32) {
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(entry),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.fluid_pipes[entry]);
        pass.set_bind_group(0, &self.fluid_bg[bg], &[]);
        pass.dispatch_workgroups(x, y, 1);
    }

    /// Fills the density buffer with the same seeded pattern the CPU engine uses.
    pub fn seed_fluid(&mut self) {
        let mut f = Fluid::new(FLUID_N, FLUID_N);
        let mut rng = 12345u32;
        let mut rand = || {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (rng >> 8) as f32 / 16777216.0
        };
        for _ in 0..45 {
            let x = rand();
            let y = rand();
            let r = 0.02 + rand() * 0.07;
            let a = 0.15 + rand() * 0.55;
            f.add_density(x, y, r, a);
        }
        self.queue.write_buffer(&self.bufs[2], 0, bytemuck::cast_slice(&f.d));
        self.queue.write_buffer(&self.bufs[0], 0, bytemuck::cast_slice(&f.u));
        self.queue.write_buffer(&self.bufs[1], 0, bytemuck::cast_slice(&f.v));
    }

    /// One fluid substep, all on the GPU.
    pub fn step_fluid(&mut self, dt: f32, src: [f32; 4]) {
        let n = ((FLUID_N as u32) + 7) / 8;
        let params = FluidParams {
            dt,
            w: FLUID_N as u32,
            h: FLUID_N as u32,
            visc: 0.0,
            stir: 1.0,
            time: 0.0,
            pad0: 0.0,
            pad1: 0.0,
        };
        self.queue.write_buffer(&self.fluid_uniform, 0, bytemuck::bytes_of(&params));
        self.queue.write_buffer(&self.fluid_src, 0, bytemuck::cast_slice(&src));

        let mut enc = self.device.create_command_encoder(&Default::default());
        self.dispatch(&mut enc, "advect_vel", 0, n, n);
        self.dispatch(&mut enc, "diverge", 0, n, n);
        for i in 0..20 {
            self.dispatch(&mut enc, "jacobi", i % 2, n, n);
        }
        self.dispatch(&mut enc, "subtract", 0, n, n);
        self.dispatch(&mut enc, "advect_dens", 0, n, n);
        self.dispatch(&mut enc, "copy_dens", 0, n, n);
        self.dispatch(&mut enc, "source", 0, n, n);
        self.queue.submit([enc.finish()]);
    }

    /// Density + sun visibility into the two 3D textures.
    pub fn build_volume(&mut self, look: &Look, time: f32, frame: u32) {
        let p = VolParams {
            nx: VOL_X as u32,
            ny: VOL_Y as u32,
            nz: VOL_Z as u32,
            frame,
            minx: -15.0,
            miny: -1.0,
            minz: -15.0,
            time,
            sizex: 30.0,
            sizey: 10.0,
            sizez: 30.0,
            fog_h: look.fog_height,
            span: look.span,
            windx: look.wind.x,
            windz: look.wind.z,
            stir: look.stir,
            sunx: look.sun.x,
            suny: look.sun.y,
            sunz: look.sun.z,
            pad: 0.0,
        };
        self.queue.write_buffer(&self.vol_uniform, 0, bytemuck::bytes_of(&p));
        self.queue.write_buffer(&self.vol_light_uniform, 0, bytemuck::cast_slice(&[look.sun.x, look.sun.y, look.sun.z, 0.0]));
        let (x, y, z) = ((VOL_X as u32 + 3) / 4, (VOL_Y as u32 + 3) / 4, (VOL_Z as u32 + 3) / 4);
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("vol"), timestamp_writes: None });
            pass.set_pipeline(&self.vol_pipe_build);
            pass.set_bind_group(0, &self.vol_bg_build, &[]);
            pass.dispatch_workgroups(x, y, z);
            pass.set_pipeline(&self.vol_pipe_light);
            pass.set_bind_group(0, &self.vol_bg_light, &[]);
            pass.dispatch_workgroups(x, y, z);
        }
        self.queue.submit([enc.finish()]);
    }

    /// Composites the frame on the GPU and returns the pixels as `0RGB` u32.
    pub fn frame(
        &mut self,
        char_col: &[u8],
        char_dep: &[f32],
        eye: V3,
        target: V3,
        look: &Look,
        char_pos: V3,
        exposure: f32,
        light_vp: &M4,
    ) -> Vec<u32> {
        let w = self.width as u32;
        let h = self.height as u32;
        // upload the CPU-rasterised character (colour + distance)
        self.queue.write_texture(
            wgpu::ImageCopyTexture { texture: &self.char_col, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            char_col,
            wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.write_texture(
            wgpu::ImageCopyTexture { texture: &self.char_dep, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(char_dep),
            wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let cam = CamUniform {
            eye: [eye.x, eye.y, eye.z, 42.0],
            target: [target.x, target.y, target.z, w as f32 / h as f32],
            sun: [look.sun.x, look.sun.y, look.sun.z, 0.0],
            sun_color: [look.sun_color[0], look.sun_color[1], look.sun_color[2], 1.0],
            sky: [look.sky[0], look.sky[1], look.sky[2], 1.0],
            ground: [look.ground[0], look.ground[1], look.ground[2], 1.0],
            misc: [look.fog_height, look.span, exposure, 48.0],
            misc2: [char_pos.x, char_pos.z, 0.9, look.stir],
            vol: [-15.0, -1.0, -15.0, 30.0],
            vol2: [10.0, 30.0, 0.0, 0.0],
        };
        self.queue.write_buffer(&self.cam_uniform, 0, bytemuck::bytes_of(&cam));
        self.queue.write_buffer(&self.light_vp_uniform, 0, bytemuck::cast_slice(&m4_to_wgsl(light_vp)));

        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("comp"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.out_view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.comp_pipe);
            pass.set_bind_group(0, &self.comp_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        enc.copy_texture_to_buffer(
            wgpu::ImageCopyTexture { texture: &self.out_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::ImageCopyBuffer {
                buffer: &self.read_buf,
                layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);

        let slice = self.read_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| { let _ = tx.send(r); });
        self.device.poll(wgpu::Maintain::Wait);
        let _ = rx.recv();
        let data = slice.get_mapped_range();
        let mut out = Vec::with_capacity(self.read_px);
        for c in data.chunks_exact(4) {
            out.push(((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32));
        }
        drop(data);
        self.read_buf.unmap();
        out
    }
}
