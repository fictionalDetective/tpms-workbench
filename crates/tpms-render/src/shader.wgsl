// SPDX-License-Identifier: Apache-2.0
//
// Raymarched implicit preview (P1-26, guide section 22).
//
// The field is evaluated in phase coordinates mapped from one cell centred on the
// origin: X = 2*pi*fract(p/L + 0.5), so precision stays bounded while the camera
// moves. A sheet is |f(X) - c| - t = 0; the march step uses the conservative
// gradient bound supplied in the uniform, with a relaxation factor below one.

struct Uniforms {
    // x = level c, y = half-thickness offset t (field units), z = cell size L (mm),
    // w = preset index (0 gyroid, 1 Schwarz P, 2 Schwarz D, 3 Neovius).
    params: vec4<f32>,
    // x = yaw (rad), y = pitch (rad), z = camera distance (cell lengths),
    // w = vertical field of view (rad).
    camera: vec4<f32>,
    // x = viewport aspect, y = debug step-colour flag, z = max steps, w = relaxation.
    viewport: vec4<f32>,
    // x = conservative phase-gradient bound K, y = field hit epsilon.
    bounds: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

const TAU: f32 = 6.2831855;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VsOut {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VsOut;
    out.position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = corner;
    return out;
}

fn field_value(p: vec3<f32>, preset: u32) -> f32 {
    if (preset == 0u) {
        return sin(p.x) * cos(p.y) + sin(p.y) * cos(p.z) + sin(p.z) * cos(p.x);
    } else if (preset == 1u) {
        return cos(p.x) + cos(p.y) + cos(p.z);
    } else if (preset == 2u) {
        return sin(p.x) * sin(p.y) * sin(p.z)
            + sin(p.x) * cos(p.y) * cos(p.z)
            + cos(p.x) * sin(p.y) * cos(p.z)
            + cos(p.x) * cos(p.y) * sin(p.z);
    }
    return 3.0 * (cos(p.x) + cos(p.y) + cos(p.z))
        + 4.0 * cos(p.x) * cos(p.y) * cos(p.z);
}

fn field_gradient(p: vec3<f32>, preset: u32) -> vec3<f32> {
    let sx = sin(p.x);
    let cx = cos(p.x);
    let sy = sin(p.y);
    let cy = cos(p.y);
    let sz = sin(p.z);
    let cz = cos(p.z);
    if (preset == 0u) {
        return vec3<f32>(
            cx * cy - sz * sx,
            cy * cz - sx * sy,
            cz * cx - sy * sz,
        );
    } else if (preset == 1u) {
        return vec3<f32>(-sx, -sy, -sz);
    } else if (preset == 2u) {
        return vec3<f32>(
            cx * (sy * sz + cy * cz) - sx * (sy * cz + cy * sz),
            sx * (cy * sz - sy * cz) + cx * (cy * cz - sy * sz),
            sx * (sy * cz - cy * sz) + cx * (cy * cz - sy * sz),
        );
    }
    return vec3<f32>(
        -3.0 * sx - 4.0 * sx * cy * cz,
        -3.0 * sy - 4.0 * cx * sy * cz,
        -3.0 * sz - 4.0 * cx * cy * sz,
    );
}

fn box_intersection(origin: vec3<f32>, dir: vec3<f32>, half_extent: f32) -> vec2<f32> {
    let tiny = vec3<f32>(1e-7);
    let safe = select(dir, tiny, abs(dir) < tiny);
    let inv = 1.0 / safe;
    let t0 = (-half_extent - origin) * inv;
    let t1 = (half_extent - origin) * inv;
    let tsmall = min(t0, t1);
    let tbig = max(t0, t1);
    let enter = max(max(tsmall.x, tsmall.y), tsmall.z);
    let leave = min(min(tbig.x, tbig.y), tbig.z);
    return vec2<f32>(enter, leave);
}

fn backdrop(uv: vec2<f32>) -> vec3<f32> {
    let top = vec3<f32>(0.050, 0.058, 0.078);
    let bottom = vec3<f32>(0.105, 0.122, 0.152);
    return mix(top, bottom, smoothstep(0.0, 1.0, uv.y));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let preset = u32(u.params.w + 0.5);
    let cell = max(u.params.z, 0.001);
    let half_extent = 0.5 * cell;
    let level = u.params.x;
    let offset = max(u.params.y, 0.0);

    let yaw = u.camera.x;
    let pitch = clamp(u.camera.y, -1.5, 1.5);
    let distance = max(u.camera.z, 0.1) * cell;
    let eye = distance * vec3<f32>(
        cos(pitch) * sin(yaw),
        sin(pitch),
        cos(pitch) * cos(yaw),
    );
    let forward = normalize(-eye);
    let right = normalize(cross(forward, vec3<f32>(0.0, 1.0, 0.0)));
    let up = cross(right, forward);
    let aspect = max(u.viewport.x, 0.001);
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let tan_half = tan(0.5 * clamp(u.camera.w, 0.2, 2.0));
    let ray_dir = normalize(
        forward
        + right * (ndc.x * aspect * tan_half)
        + up * (ndc.y * tan_half),
    );

    var color = backdrop(in.uv);
    let hit = box_intersection(eye, ray_dir, half_extent);
    let t_enter = max(hit.x, 0.0);
    let t_exit = hit.y;
    let debug_steps = u.viewport.y > 0.5;

    if (t_exit > t_enter) {
        let k_phase = max(u.bounds.x, 1.0);
        let k_phys = k_phase * TAU / cell;
        let relaxation = clamp(u.viewport.w, 0.2, 0.95);
        let epsilon = max(u.bounds.y, 1e-5);
        let max_steps = u32(max(u.viewport.z, 1.0));
        let min_step = 0.00025 * cell;
        var t = t_enter;
        var steps = 0u;
        var found = false;
        var hit_p = vec3<f32>(0.0);

        while (steps < max_steps && t < t_exit) {
            let p = eye + ray_dir * t;
            let phase = TAU * fract(p / cell + vec3<f32>(0.5));
            let value = field_value(phase, preset);
            let d = abs(value - level) - offset;
            if (d < epsilon) {
                found = true;
                hit_p = p;
                break;
            }
            let step = max(min_step, (d / k_phys) * relaxation);
            t = t + step;
            steps = steps + 1u;
        }

        if (found) {
            let phase = TAU * fract(hit_p / cell + vec3<f32>(0.5));
            var normal = field_gradient(phase, preset);
            let normal_len = length(normal);
            if (normal_len > 1e-6) {
                normal = normal / normal_len;
            } else {
                normal = -ray_dir;
            }
            if (dot(normal, ray_dir) > 0.0) {
                normal = -normal;
            }
            let view = -ray_dir;
            let key_dir = normalize(vec3<f32>(0.55, 0.85, 0.45));
            let fill_dir = normalize(vec3<f32>(-0.65, 0.25, -0.35));
            let diffuse = max(dot(normal, key_dir), 0.0);
            let fill = max(dot(normal, fill_dir), 0.0) * 0.25;
            let specular = pow(max(dot(normal, normalize(key_dir + view)), 0.0), 48.0) * 0.35;
            let rim = pow(1.0 - max(dot(normal, view), 0.0), 2.5) * 0.22;
            let warm = clamp((level + 0.25) / 1.4, 0.0, 1.0);
            let base = mix(
                vec3<f32>(0.10, 0.42, 0.72),
                vec3<f32>(0.82, 0.42, 0.14),
                warm,
            );
            color = base * (0.20 + 0.95 * diffuse + fill)
                + vec3<f32>(specular + rim) * vec3<f32>(0.85, 0.92, 1.0);
            if (debug_steps) {
                let ratio = clamp(f32(steps) / f32(max_steps), 0.0, 1.0);
                color = mix(
                    vec3<f32>(0.10, 0.35, 0.85),
                    vec3<f32>(0.95, 0.30, 0.15),
                    ratio,
                );
            }
        }
    }

    return vec4<f32>(color, 1.0);
}
