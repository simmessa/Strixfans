//! Deterministic GPU compute load for the GPU heat-soak benchmark.
//!
//! The workload is a WGSL storage-buffer kernel. It runs on a dedicated
//! worker thread with a bounded queue of submissions, keeping the GPU busy
//! without allowing unbounded command-buffer accumulation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferDescriptor, BufferUsages,
    ComputePipeline, ComputePipelineDescriptor, Device, PipelineLayoutDescriptor, Queue,
    ShaderSource, ShaderStages,
};

// Enough invocations to keep the compute units occupied between CPU-side
// submissions. The buffer is only 256 KiB.
const WORKERS: u32 = 65_536;
const WORKGROUP_SIZE: u32 = 64;
// Never wait after every dispatch: that creates GPU idle gaps. Keep a small,
// bounded queue of command buffers so the GPU has work while the CPU prepares
// the next one.
const MAX_IN_FLIGHT: usize = 8;
const SHADER: &str = r#"
@group(0) @binding(0) var<storage, read_write> data: array<u32>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    if (index >= arrayLength(&data)) {
        return;
    }
    var x = data[index] | 1u;
    var f = 1.0;
    for (var i = 0u; i < 2048u; i = i + 1u) {
        x = x * 1664525u + 1013904223u;
        f = f * 1.0000001 + f32(x & 65535u) * 0.000001;
        x = x ^ bitcast<u32>(f);
    }
    data[index] = x;
}
"#;

struct Resources {
    device: Device,
    queue: Queue,
    pipeline: ComputePipeline,
    bind_group: BindGroup,
    // Keep the storage buffer alive for as long as the bind group is used.
    _buffer: Buffer,
}

pub struct GpuLoad {
    stop: Arc<AtomicBool>,
    handles: Vec<JoinHandle<()>>,
    joined: bool,
}

impl GpuLoad {
    /// Initialize a compute device and start loading the GPU for `duration`.
    /// Initialization errors are returned before the UI starts a run.
    pub fn start(duration: Duration) -> Result<Self, String> {
        let resources = create_resources()?;
        let stop = Arc::new(AtomicBool::new(false));
        let until = Instant::now() + duration;
        let worker_stop = stop.clone();
        let handle = std::thread::Builder::new()
            .name("gpu-bench-load".into())
            .spawn(move || run_gpu(resources, worker_stop, until))
            .map_err(|e| format!("starting GPU load worker: {}", e))?;
        Ok(Self {
            stop,
            handles: vec![handle],
            joined: false,
        })
    }

    /// A no-GPU worker for deterministic state-machine tests.
    #[cfg(test)]
    pub(crate) fn fake(duration: Duration) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let until = Instant::now() + duration;
        let worker_stop = stop.clone();
        let handle = std::thread::Builder::new()
            .name("gpu-bench-fake-load".into())
            .spawn(move || {
                while !worker_stop.load(Ordering::Relaxed) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(10));
                }
            })
            .expect("spawn fake GPU worker");
        Self {
            stop,
            handles: vec![handle],
            joined: false,
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn join(&mut self) {
        if self.joined {
            return;
        }
        self.joined = true;
        self.stop();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

fn create_resources() -> Result<Resources, String> {
    pollster::block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no GPU compute adapter: {}", e))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| format!("creating GPU compute device: {}", e))?;

        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("Strix Fans GPU benchmark layout"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("Strix Fans GPU benchmark pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Strix Fans deterministic GPU kernel"),
            source: ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("Strix Fans GPU benchmark pipeline"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Strix Fans GPU benchmark storage"),
            size: (WORKERS * std::mem::size_of::<u32>() as u32) as u64,
            usage: BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Strix Fans GPU benchmark bind group"),
            layout: &layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        Ok(Resources {
            device,
            queue,
            pipeline,
            bind_group,
            _buffer: buffer,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::SHADER;

    #[test]
    fn shader_is_valid_wgsl() {
        let module =
            wgpu::naga::front::wgsl::parse_str(SHADER).expect("GPU benchmark shader should parse");
        let mut validator = wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("GPU benchmark shader should validate");
    }
}

fn run_gpu(resources: Resources, stop: Arc<AtomicBool>, until: Instant) {
    let Resources {
        device,
        queue,
        pipeline,
        bind_group,
        ..
    } = resources;
    let mut pending = std::collections::VecDeque::new();
    while !stop.load(Ordering::Relaxed) && Instant::now() < until {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Strix Fans GPU benchmark dispatch"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(WORKERS / WORKGROUP_SIZE, 1, 1);
        }
        let submission = queue.submit(Some(encoder.finish()));
        pending.push_back(submission);
        if pending.len() >= MAX_IN_FLIGHT {
            let oldest = pending.pop_front().expect("pending GPU submission");
            if device
                .poll(wgpu::PollType::WaitForSubmissionIndex(oldest))
                .is_err()
            {
                crate::log_error("GPU benchmark dispatch failed");
                break;
            }
        }
    }
    // Dropping a device with unfinished submissions can stall or lose work.
    // Drain the bounded queue before returning the worker thread.
    for submission in pending {
        if device
            .poll(wgpu::PollType::WaitForSubmissionIndex(submission))
            .is_err()
        {
            crate::log_error("GPU benchmark dispatch failed while stopping");
            break;
        }
    }
}
